//! The tasks as the owner's app reads them.

use client_contract::{BotId, CancelTask, Command, ReadTasks, Reply, Task, TaskState};

use super::client::ACCEPTED;
use super::{Duration, HANG, Owner};

/// How many of its steps are done.
pub fn done(task: &Task) -> usize {
    let done = |step: &&client_contract::TaskStep| step.done_at.is_some();
    task.steps.iter().filter(done).count()
}

impl Owner {
    async fn tasks(&mut self, bot: &str, ended: bool) -> Vec<Task> {
        let read = ReadTasks {
            bot_id: Some(BotId(bot.into())),
            ended,
            before: None,
        };
        match self.client.ask(Command::ReadTasks(read)).await {
            Reply::TasksRead(page) => page.tasks.to_vec(),
            other => panic!("not a page of tasks: {other:?}"),
        }
    }

    /// The tasks of the bot that did not end, and those that did. One that ends between the two looks is of those that
    /// did.
    pub async fn all_tasks(&mut self, bot: &str) -> (Vec<Task>, Vec<Task>) {
        let mut open = self.tasks(bot, false).await;
        let ended = self.tasks(bot, true).await;
        open.retain(|task| ended.iter().all(|over| over.task_id != task.task_id));
        (open, ended)
    }

    /// The one task the bot ever had, once it is as `like` says.
    pub async fn until_task(&mut self, bot: &str, like: impl Fn(&Task) -> bool) -> Task {
        let within = tokio::time::Instant::now() + HANG;
        loop {
            let (open, ended) = self.all_tasks(bot).await;
            let all: Vec<_> = open.into_iter().chain(ended).collect();
            assert!(all.len() < 2, "more than one task: {all:#?}");
            if let Some(task) = all.iter().find(|task| like(task)) {
                return task.clone();
            }
            let late = tokio::time::Instant::now() > within;
            assert!(!late, "the task is still {all:#?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The same, once the task stands so.
    pub async fn until_stands(&mut self, bot: &str, state: TaskState) -> Task {
        self.until_task(bot, |task| task.state == state).await
    }

    pub async fn cancels(&mut self, task: &Task) {
        let task_id = task.task_id.clone();
        let cancel = Command::CancelTask(CancelTask { task_id });
        assert_eq!(self.client.ask(cancel).await, ACCEPTED);
    }
}
