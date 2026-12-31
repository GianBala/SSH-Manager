/** Quando refazer uma sessão que caiu. É a mesma regra dos túneis, em `reconnection.rs`. */

/**
 * Uma conexão que durou menos do que isto não provou que o problema passou, e a contagem segue de onde
 * estava. Sem isso, um servidor que derruba todo mundo receberia uma tentativa por segundo.
 */
export const STEADY = 60_000;

const FIRST_WAITS = [1, 2, 5, 10, 30];
const WAIT = 60;
const ATTEMPTS = 30;

/** Milissegundos até a tentativa `attempt`, contada a partir de zero. `null` é hora de desistir. */
export const waitBefore = (attempt: number): number | null =>
  attempt < ATTEMPTS ? (FIRST_WAITS[attempt] ?? WAIT) * 1000 : null;
