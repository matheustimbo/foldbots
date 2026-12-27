import 'package:app/screens/tasks/task_facts.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

import 'tasks_kit.dart';

/// What the app says of a task, for each state that the contract has and for those that it may gain.
void main() {
  String short(Task task) => shortOf(task, 'Vega');

  test('says each state in a few words', () {
    expect(short(suite()), 'Passo 3 de 4');
    expect(short(suite(done: 4)), 'Trabalhando', reason: 'all are done, and it goes on');
    expect(short(taskOf('t', 'vega', 'Sem passos', [])), 'Trabalhando');
    expect(short(suite(state: waits(SuspendReasonKnown.awaitingAuthorization))), 'Espera sua resposta');
    expect(short(suite(state: waits(SuspendReasonKnown.stepsLeft))), 'Parou com 2 passos por fazer');
    expect(short(suite(done: 3, state: waits(SuspendReasonKnown.stepsLeft))), 'Parou com 1 passo por fazer');
    expect(short(suite(state: waits(SuspendReasonKnown.rateLimited))), 'Espera o limite do Claude');
    expect(short(suite(state: waits(SuspendReasonKnown.botPaused))), 'Vega está em pausa');
    expect(short(suite(state: waits(SuspendReasonKnown.serverOffline))), 'O computador não responde');
    expect(short(suite(state: const TaskStateWaiting())), 'Espera a vez');
    expect(short(suite(state: const TaskStateWaiting(), attempt: 2)), 'Vai tentar de novo');
    expect(short(suite(outcome: const TaskOutcomeDone())), 'Concluída');
    expect(short(suite(outcome: const FailedTask(why: TaskFailureUnknown('sunspots')))), 'Não deu certo');
    expect(short(suite(outcome: const TaskOutcomeCancelled())), 'Cancelada');
  });

  test('of what it does not know says only that it stopped, or that it ended', () {
    final reason = suite(state: waits(const SuspendReasonUnknown('sunspots')));
    final state = suite(state: const TaskStateUnknown({'state': 'dreaming'}));
    final outcome = suite(outcome: const TaskOutcomeUnknown({'how': 'merged'}));
    expect([short(reason), short(state), short(outcome)], ['Parada', 'Parada', 'Terminada']);
    expect(TaskLook.of(reason).waitsForOwner, isFalse);
    expect([TaskLook.of(state).isOpen, TaskLook.of(outcome).isOpen], [true, false]);
  });

  test('has begun when anything may have been done of it', () {
    const waiting = TaskStateWaiting();
    expect(hasBegun(taskOf('t', 'vega', 'T', ['a'], state: waiting)), isFalse);
    expect(hasBegun(taskOf('t', 'vega', 'T', ['a'], state: waiting, attempt: 2)), isTrue);
    expect(hasBegun(taskOf('t', 'vega', 'T', ['a'], state: waiting, resumed: 3)), isTrue);
    expect(hasBegun(taskOf('t', 'vega', 'T', ['a', 'b'], state: waiting, done: 1)), isTrue);
    expect(hasBegun(suite(done: 0)), isTrue);
  });
}
