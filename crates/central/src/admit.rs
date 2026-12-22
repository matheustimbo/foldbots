//! What a bot asks, checked against the contract's bounds before the owner can see it. What does
//! not fit is denied whole: what an owner approves is never cut.

use crate::engine::{Ask, Asked, Denial, RawText};
use client_contract::bounds::{
    APPROVALS_MAX, COMMAND_LINE_MAX, DESTINATION_PARTS_MAX, ID_MAX, NAME_MAX, OPTIONS_MAX,
    PATH_MAX, PATHS_MAX, QUESTIONS_MAX, REASON_MAX, REFUSALS_MAX, SUMMARY_MAX,
};
use client_contract::{
    AppAccess, AppPermission, Approval, ChangeFiles, ClaimedAction, ClaimedName, ClaimedPath,
    ClaimedReason, ClaimedSummary, CommandLine, FileChange, FilePath, List, Question,
    QuestionOption, Questions, ReadFiles, Recommendation, Refusal, RequestDetail, RunCommand, Text,
};
use std::collections::HashSet;

/// The most bytes one report of a request may carry. More than every bound of the contract
/// allows at once, so a larger one is past some bound and is denied before it is queued.
const ASKED_BYTES_MAX: usize = 4 * 1024 * 1024;

/// A request within the contract's bounds.
pub(crate) struct Admitted {
    pub title: &'static str,
    pub summary: ClaimedSummary,
    pub reason: Option<ClaimedReason>,
    pub detail: RequestDetail,
    pub approvals: Vec<Approval>,
    pub refusals: Vec<Refusal>,
    pub recommended: Option<Recommendation>,
}

/// Whether a request is small enough to queue: every list within its bound, and the text within
/// [`ASKED_BYTES_MAX`]. The lists are counted first, so what this costs, and what [`admit`] then
/// costs the core, is bounded however much the engine sent.
pub(crate) fn within_size(asked: &Asked) -> bool {
    let lists = asked.approvals.len() <= APPROVALS_MAX
        && asked.refusals.len() <= REFUSALS_MAX
        && match &asked.ask {
            Ask::RunCommand { destination, .. } => destination.len() <= DESTINATION_PARTS_MAX,
            Ask::ReadFiles { paths } => paths.len() <= PATHS_MAX,
            Ask::ChangeFiles { files } => files.len() <= PATHS_MAX,
            Ask::AppPermission { .. } | Ask::AppAccess { .. } => true,
            Ask::Questions(questions) => {
                questions.len() <= QUESTIONS_MAX
                    && questions.iter().all(|q| q.options.len() <= OPTIONS_MAX)
            }
        };
    lists && asked.channel.0.len() <= ID_MAX && weight(asked) <= ASKED_BYTES_MAX
}

pub(crate) fn admit(asked: &Asked) -> Result<Admitted, Denial> {
    if !within_size(asked) {
        return Err(Denial::PastABound);
    }
    let (title, detail) = detail(&asked.ask)?;
    answers(asked, matches!(asked.ask, Ask::Questions(_)))?;
    Ok(Admitted {
        recommended: recommended(asked, &detail),
        title,
        summary: ClaimedSummary(bounded(&asked.summary, SUMMARY_MAX)?),
        reason: asked
            .reason
            .as_ref()
            .map(|r| bounded(r, REASON_MAX).map(ClaimedReason))
            .transpose()?,
        detail,
        approvals: asked.approvals.clone(),
        refusals: asked.refusals.clone(),
    })
}

/// The option the bot recommends, when the request may carry the mark and has that option. A mark
/// that may not stand is dropped, and the request stays: it asks the same without it.
fn recommended(asked: &Asked, detail: &RequestDetail) -> Option<Recommendation> {
    let Questions { questions } = match detail {
        RequestDetail::Questions(questions) => questions,
        // What the owner allows here cannot be undone: a command that ran has run, and what a bot
        // read or reached it has seen. No bot leans on that choice. The contract lists these.
        RequestDetail::RunCommand(_)
        | RequestDetail::ReadFiles(_)
        | RequestDetail::ChangeFiles(_)
        | RequestDetail::AppPermission(_)
        | RequestDetail::AppAccess(_)
        | RequestDetail::Unknown(_) => return None,
    };
    let mark = asked.recommended.as_ref()?;
    let option = mark.option.text()?;
    let named = questions
        .get(mark.question)?
        .options
        .iter()
        .find(|o| o.label.as_str() == option)?;
    Some(Recommendation {
        question: u32::try_from(mark.question).ok()?,
        option: named.label.clone(),
    })
}

fn detail(ask: &Ask) -> Result<(&'static str, RequestDetail), Denial> {
    let app = |app: &Option<RawText>| {
        app.as_ref()
            .map(|a| bounded(a, NAME_MAX).map(ClaimedName))
            .transpose()
    };
    Ok(match ask {
        Ask::RunCommand {
            command,
            directory,
            destination,
        } => (
            "May I run this command?",
            RequestDetail::RunCommand(RunCommand {
                command: CommandLine(fact(command, COMMAND_LINE_MAX)?),
                directory: directory
                    .as_ref()
                    .map(|d| bounded(d, PATH_MAX).map(ClaimedPath))
                    .transpose()?,
                destination: list(destination, |part| bounded(part, NAME_MAX).map(ClaimedName))?,
            }),
        ),
        Ask::ReadFiles { paths } => (
            "May I read these files?",
            RequestDetail::ReadFiles(ReadFiles {
                paths: some(paths, |path| fact(path, PATH_MAX).map(FilePath))?,
            }),
        ),
        Ask::ChangeFiles { files } => (
            "May I change these files?",
            RequestDetail::ChangeFiles(ChangeFiles {
                files: some(files, |file| {
                    Ok(FileChange {
                        path: FilePath(fact(&file.path, PATH_MAX)?),
                        added: file.added,
                        removed: file.removed,
                    })
                })?,
            }),
        ),
        Ask::AppPermission { app: named, action } => (
            "May an app act for you?",
            RequestDetail::AppPermission(AppPermission {
                app: app(named)?,
                action: ClaimedAction(bounded(action, SUMMARY_MAX)?),
            }),
        ),
        Ask::AppAccess { app: named, action } => (
            "May I reach a connected app?",
            RequestDetail::AppAccess(AppAccess {
                app: app(named)?,
                action: ClaimedAction(bounded(action, SUMMARY_MAX)?),
            }),
        ),
        Ask::Questions(questions) => (
            "Questions for you",
            RequestDetail::Questions(Questions {
                questions: some(questions, |q| {
                    let mut labels = HashSet::new();
                    if !q.options.iter().all(|(label, _)| labels.insert(label)) {
                        return Err(Denial::LabelTwice);
                    }
                    Ok(Question {
                        header: text(&q.header)?,
                        prompt: text(&q.prompt)?,
                        options: list(&q.options, |(label, description)| {
                            Ok(QuestionOption {
                                label: text(label)?,
                                description: text(description)?,
                            })
                        })?,
                        multiple: q.multiple,
                        own_words: q.own_words,
                        required: q.required,
                    })
                })?,
            }),
        ),
    })
}

/// The answers fit what is asked: replying answers questions and nothing else, no answer comes
/// twice, each is one the contract knows, and the owner can always refuse.
fn answers(asked: &Asked, questions: bool) -> Result<(), Denial> {
    let approvals_fit = asked.approvals.iter().all(|a| match a {
        Approval::Reply => questions,
        Approval::ApproveOnce | Approval::ApproveForSession => !questions,
        Approval::Unknown(_) => false,
    });
    let refusals_fit = !asked.refusals.is_empty()
        && asked
            .refusals
            .iter()
            .all(|r| !matches!(r, Refusal::Unknown(_)));
    let once = asked
        .approvals
        .iter()
        .enumerate()
        .all(|(i, a)| !asked.approvals[..i].contains(a))
        && asked
            .refusals
            .iter()
            .enumerate()
            .all(|(i, r)| !asked.refusals[..i].contains(r));
    if approvals_fit && refusals_fit && once {
        Ok(())
    } else {
        Err(Denial::Answers)
    }
}

/// How many bytes of text the engine sent.
fn weight(asked: &Asked) -> usize {
    let len = |t: &RawText| t.bytes().len();
    let maybe = |t: &Option<RawText>| t.as_ref().map_or(0, len);
    let ask = match &asked.ask {
        Ask::RunCommand {
            command,
            directory,
            destination,
        } => len(command) + maybe(directory) + destination.iter().map(len).sum::<usize>(),
        Ask::ReadFiles { paths } => paths.iter().map(len).sum(),
        Ask::ChangeFiles { files } => files.iter().map(|f| len(&f.path)).sum(),
        Ask::AppPermission { app, action } | Ask::AppAccess { app, action } => {
            maybe(app) + len(action)
        }
        Ask::Questions(questions) => questions
            .iter()
            .map(|q| {
                let options = q
                    .options
                    .iter()
                    .map(|(l, d)| len(l) + len(d))
                    .sum::<usize>();
                len(&q.header) + len(&q.prompt) + options
            })
            .sum(),
    };
    let mark = asked.recommended.as_ref().map_or(0, |r| len(&r.option));
    len(&asked.summary) + maybe(&asked.reason) + ask + mark
}

fn bounded(raw: &RawText, max: usize) -> Result<String, Denial> {
    let text = raw.text().ok_or(Denial::NotText)?;
    if text.len() > max && text.chars().count() > max {
        return Err(Denial::PastABound);
    }
    Ok(text.to_owned())
}

/// A command line or a path: what will be run or touched, so never empty, and without U+0000,
/// which neither can hold.
fn fact(raw: &RawText, max: usize) -> Result<String, Denial> {
    let text = bounded(raw, max)?;
    if text.is_empty() {
        Err(Denial::AsksNothing)
    } else if text.contains('\0') {
        Err(Denial::NotText)
    } else {
        Ok(text)
    }
}

fn text<const MAX: usize>(raw: &RawText) -> Result<Text<MAX>, Denial> {
    let text = raw.text().ok_or(Denial::NotText)?;
    Text::new(text).map_err(|_| Denial::PastABound)
}

fn list<T, U, const MAX: usize>(
    items: &[T],
    each: impl Fn(&T) -> Result<U, Denial>,
) -> Result<List<U, MAX>, Denial> {
    if items.len() > MAX {
        return Err(Denial::PastABound);
    }
    let items = items.iter().map(each).collect::<Result<Vec<U>, Denial>>()?;
    List::new(items).map_err(|_| Denial::PastABound)
}

/// A list that asks something only when it holds something.
fn some<T, U, const MAX: usize>(
    items: &[T],
    each: impl Fn(&T) -> Result<U, Denial>,
) -> Result<List<U, MAX>, Denial> {
    if items.is_empty() {
        return Err(Denial::AsksNothing);
    }
    list(items, each)
}
