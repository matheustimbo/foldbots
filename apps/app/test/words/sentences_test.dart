import 'package:app/screens/new_bot/making_words.dart';
import 'package:app/words/sentences.dart';
import 'package:app/words/words.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

void main() {
  test('says why something the owner asked for did not happen', () {
    expect(
      {
        for (final reason in [
          const Rejected(CommandRejectionKnown.busy),
          const Rejected(CommandRejectionUnknown('later')),
          ...Unheard.values,
        ])
          '$reason': whyNot(reason),
      }.values,
      [
        t.refusal(CommandRejectionKnown.busy),
        t.unknownRefusal,
        t.refusalUndecodable,
        t.refusalUnknownReply,
        t.devices.noAnswer,
        t.devices.noAnswer,
      ],
    );
  });

  test('says of a full space and of full notices what is true where it is said', () {
    const full = Rejected(CommandRejectionKnown.spaceFull);
    expect(
      notSentText(full),
      'Não enviada. O espaço está cheio. O texto continua aqui para você enviar quando houver lugar.',
    );
    expect(whyNot(full), 'O espaço está cheio. Tente de novo quando houver lugar.');
    const notices = Rejected(CommandRejectionKnown.noticesFull);
    final edited = failedEditText(const ClientState(), const EditBot(botId: BotId('bot-1')), const Failed(notices));
    expect(edited.says, 'Há avisos demais deste bot esperando. Dispense alguns em outro aparelho.');
    expect(whyNot(notices), 'Há avisos demais esperando. Dispense alguns antes.');
    expect(
      whyNot(const Rejected(CommandRejectionKnown.botNotInChannel)),
      'O bot não está nessa conversa, ou ela não existe mais.',
    );
  });

  test('says what the owner answered', () {
    const token = ApprovalToken('t');
    expect(
      [
        const OnceApproval(approvalToken: token),
        const SessionApproval(approvalToken: token),
        const RequestReplyDeny(),
        const DenialNote(note: 'use a outra pasta'),
        const RequestReplyCancelTask(),
        const RequestReplyDismiss(),
        const Replies(
          approvalToken: token,
          replies: [
            QuestionReply(chosen: ['Azul', 'Verde'], ownWords: 'ou lilás'),
            QuestionReply(chosen: []),
            QuestionReply(chosen: ['Sim']),
          ],
        ),
        const Replies(
          approvalToken: token,
          replies: [QuestionReply(chosen: [])],
        ),
        const RequestReplyUnknown({'answer': 'later'}),
      ].map(replyText),
      [
        'Aprovar',
        'Aprovar nesta sessão',
        'Negar',
        'Negar\nuse a outra pasta',
        'Cancelar a tarefa',
        'Dispensar a pergunta',
        'Azul, Verde, ou lilás\nSim',
        null,
        null,
      ],
    );
  });

  test('says how a request ended, and who answered it', () {
    const me = ClientId('me');
    ClientAnswer from(String id) => ClientAnswer(clientId: ClientId(id), answer: RequestAnswerKnown.deny);
    expect(endedText(from('me'), me), (head: t.ended.here, answered: true, words: 'Negar'));
    expect(endedText(from('other'), me).head, t.ended.elsewhere);
    expect(endedText(const EngineAnswer(answer: RequestAnswerKnown.reply), me), (
      head: t.ended.outside,
      answered: true,
      words: null,
    ));
    expect(
      [
        null,
        const ResolutionExpired(),
        const ResolutionWithdrawn(),
        const ResolutionTaskCancelled(),
      ].map((each) => endedText(each, me)),
      [
        for (final head in [t.ended.missed, t.ended.expired, t.ended.withdrawn, t.ended.taskCancelled])
          (head: head, answered: false, words: null),
      ],
    );
    expect(endedText(const ResolutionUnknown({'by': 'later'}), me).head, t.ended.unknown);
  });
}
