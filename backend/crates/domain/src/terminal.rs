/// Tamanho do terminal em colunas e linhas, sempre dentro de limites seguros.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalSize {
    cols: u16,
    rows: u16,
}

impl TerminalSize {
    const MAX: u16 = 1000;

    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            cols: cols.clamp(1, Self::MAX),
            rows: rows.clamp(1, Self::MAX),
        }
    }

    pub fn cols(self) -> u16 {
        self.cols
    }

    pub fn rows(self) -> u16 {
        self.rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_within_limits() {
        assert_eq!(TerminalSize::new(0, 0), TerminalSize::new(1, 1));
        assert_eq!(TerminalSize::new(u16::MAX, 40).cols(), 1000);
    }
}
