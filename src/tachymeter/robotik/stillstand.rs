// Zweck:    Stillstand des Prismas aus den laufenden Messwerten erkennen
// Hardware: keine
// Autor:    Johann Gerner

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Zeitraum, über den das Prisma ruhig stehen muss, und Mindestzahl der Werte.
pub const DAUER: Duration = Duration::from_secs(1);
const MIN_WERTE: usize = 3;
const GON_ZU_RAD: f64 = std::f64::consts::PI / 200.0;

/// Örtliche Lage (Instrument = Ursprung): x, y, z [m].
pub fn lokal(hz_gon: f64, v_gon: f64, s: f64) -> [f64; 3] {
    let (hz, v) = (hz_gon * GON_ZU_RAD, v_gon * GON_ZU_RAD);
    [s * v.sin() * hz.sin(), s * v.sin() * hz.cos(), s * v.cos()]
}

pub fn abstand(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.iter().zip(b).map(|(p, q)| (p - q).powi(2)).sum::<f64>().sqrt()
}

#[derive(Default)]
pub struct Stillstand {
    werte: VecDeque<(Instant, [f64; 3])>,
}

impl Stillstand {
    pub fn leeren(&mut self) {
        self.werte.clear();
    }

    pub fn fuege_hinzu(&mut self, zeit: Instant, p: [f64; 3]) {
        self.werte.push_back((zeit, p));
        // Ein Wert, der mindestens die ganze Dauer zurückliegt, bleibt erhalten
        while self.werte.len() > 1 && zeit.saturating_duration_since(self.werte[1].0) >= DAUER {
            self.werte.pop_front();
        }
    }

    /// Lagen alle Werte der letzten Sekunde innerhalb der Schwellen (größte Abweichung vom Mittel)?
    pub fn ruhig(&self, lage_mm: f64, hoehe_mm: f64) -> bool {
        let (Some(a), Some(b)) = (self.werte.front(), self.werte.back()) else {
            return false;
        };
        if self.werte.len() < MIN_WERTE || b.0.saturating_duration_since(a.0) < DAUER {
            return false;
        }
        let n = self.werte.len() as f64;
        let mut m = [0.0; 3];
        for (_, p) in &self.werte {
            for i in 0..3 {
                m[i] += p[i] / n;
            }
        }
        self.werte.iter().all(|(_, p)| (p[0] - m[0]).hypot(p[1] - m[1]) * 1000.0 <= lage_mm && (p[2] - m[2]).abs() * 1000.0 <= hoehe_mm)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ruhig_erst_nach_einer_sekunde_und_innerhalb_der_schwellen() {
        let t = Instant::now();
        let mut s = Stillstand::default();
        for i in 0..5 {
            s.fuege_hinzu(t + Duration::from_millis(i * 200), [10.0, 0.001, 1.0]);
        }
        assert!(!s.ruhig(3.0, 5.0));
        s.fuege_hinzu(t + Duration::from_millis(1000), [10.0, 0.0, 1.0]);
        assert!(s.ruhig(3.0, 5.0));
        s.fuege_hinzu(t + Duration::from_millis(1200), [10.02, 0.0, 1.0]);
        assert!(!s.ruhig(3.0, 5.0));
    }

    #[test]
    fn lokale_lage() {
        let p = lokal(100.0, 100.0, 5.0);
        assert!((p[0] - 5.0).abs() < 1e-9 && p[1].abs() < 1e-9 && p[2].abs() < 1e-9);
    }
}
