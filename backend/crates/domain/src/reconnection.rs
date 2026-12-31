//! Quando tentar de novo uma conexão que caiu sozinha. As sessões seguem a mesma regra na tela, em
//! `reconnection.ts`.

use std::time::Duration;

/// Uma conexão que durou menos do que isto não provou que o problema passou, e a contagem segue de
/// onde estava. Sem isso, um servidor que derruba todo mundo receberia uma tentativa por segundo.
pub const STEADY: Duration = Duration::from_secs(60);

const FIRST_WAITS: [u64; 5] = [1, 2, 5, 10, 30];
const WAIT: u64 = 60;
const ATTEMPTS: u32 = 30;

/// Quanto esperar antes da tentativa `attempt`, contada a partir de zero. `None` é hora de desistir.
pub fn wait_before(attempt: u32) -> Option<Duration> {
    let first = FIRST_WAITS.get(attempt as usize).copied();
    (attempt < ATTEMPTS).then(|| Duration::from_secs(first.unwrap_or(WAIT)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_longer_each_time_and_then_gives_up() {
        let waits: Vec<_> = (0..).map_while(wait_before).map(|w| w.as_secs()).collect();
        assert_eq!(waits[..7], [1, 2, 5, 10, 30, 60, 60]);
        assert_eq!(waits.len(), 30);
        assert_eq!(wait_before(u32::MAX), None);
    }
}
