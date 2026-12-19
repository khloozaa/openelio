//! Reads residuals out of OpenFOAM solver log lines.
pub struct Residual {
    pub time: f64,
    pub field: String,
    pub initial: f64,
}

pub struct ResidualParser {
    time: f64, // remembers the last "Time = ..." line
}

impl Default for ResidualParser {
    fn default() -> Self {
        Self::new()
    }
}

impl ResidualParser {
    pub fn new() -> Self {
        Self { time: 0.0 }
    }

    pub fn parse(&mut self, line: &str) -> Option<Residual> {
        if let Some(rest) = line.strip_prefix("Time = ") {
            if let Ok(t) = rest.trim().parse::<f64>() {
                self.time = t;
            }
            return None;
        }
        let after = line.split("Solving for ").nth(1)?;
        let field = after.split(',').next()?.trim().to_string();
        let initial = after
            .split("Initial residual = ")
            .nth(1)?
            .split(',')
            .next()?
            .trim()
            .parse()
            .ok()?;
        Some(Residual { time: self.time, field, initial })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_residual_line() {
        let mut p = ResidualParser::new();
        assert!(p.parse("Time = 0.005").is_none());
        let r = p
            .parse("smoothSolver:  Solving for Ux, Initial residual = 1, Final residual = 8.9e-06, No Iterations = 19")
            .unwrap();
        assert_eq!(r.field, "Ux");
        assert_eq!(r.initial, 1.0);
        assert_eq!(r.time, 0.005);
    }

    #[test]
    fn ignores_other_lines() {
        let mut p = ResidualParser::new();
        assert!(p.parse("ExecutionTime = 0.01 s").is_none());
    }
}
