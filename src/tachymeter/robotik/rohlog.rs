// Zweck:    Vollständiges GeoCOM-Rohprotokoll je Projekt ({Projekt}-GeoCOM.log, nur anhängen) und Lesen für die Wiedergabe
// Hardware: Leica iCON iCR70
// Autor:    Johann Gerner

use std::fs::{File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use chrono::{Local, NaiveDateTime};

const ZEIT: &str = "%Y-%m-%dT%H:%M:%S%.3f";

#[derive(Default)]
pub struct Rohlog {
    datei: Option<(PathBuf, File)>,
    /// Letzter Schreibfehler zur Meldung.
    pub fehler: Option<String>,
}

impl Rohlog {
    pub fn schreibe(&mut self, pfad: Option<&Path>, richtung: char, zeile: &str) {
        let Some(p) = pfad else {
            self.datei = None;
            return;
        };
        if self.datei.as_ref().is_none_or(|d| d.0 != p) {
            match OpenOptions::new().create(true).append(true).open(p) {
                Ok(f) => self.datei = Some((p.to_path_buf(), f)),
                Err(e) => {
                    self.fehler = Some(format!("GeoCOM-Rohprotokoll kann nicht geschrieben werden: {e}"));
                    return;
                }
            }
        }
        if let Some((_, f)) = self.datei.as_mut()
            && let Err(e) = f.write_all(format!("{} {richtung} {}\r\n", Local::now().format(ZEIT), zeile.trim()).as_bytes())
        {
            self.fehler = Some(format!("GeoCOM-Rohprotokoll: {e}"));
        }
    }
}

/// Ein Datensatz des Rohprotokolls.
#[derive(Clone, Debug, PartialEq)]
pub struct Satz {
    pub zeit: NaiveDateTime,
    /// '>' gesendet, '<' empfangen, '#' Hinweis
    pub richtung: char,
    pub zeile: String,
    /// RPC der zugehörigen Anfrage (bei Antworten über die Transaktionsnummer).
    pub rpc: i32,
}

fn anfrage_kennung(z: &str) -> Option<(i32, usize)> {
    let (rpc, tr) = z.strip_prefix("%R1Q,")?.split_once(':')?.0.split_once(',')?;
    Some((rpc.trim().parse().ok()?, tr.trim().parse().ok()?))
}

/// Liest ein Rohprotokoll; unlesbare Zeilen werden übersprungen.
pub fn lies(pfad: &Path) -> io::Result<Vec<Satz>> {
    let mut aus = Vec::new();
    let mut offen: [i32; 8] = [0; 8];
    let mut letzter = 0;
    for roh in BufReader::new(File::open(pfad)?).split(b'\n') {
        let roh = roh?;
        let z = String::from_utf8_lossy(&roh);
        let mut t = z.trim().splitn(3, ' ');
        let (Some(zeit), Some(r), Some(zeile)) = (t.next(), t.next(), t.next()) else {
            continue;
        };
        let (Ok(zeit), Some(richtung)) = (NaiveDateTime::parse_from_str(zeit, ZEIT), r.chars().next()) else {
            continue;
        };
        let mut rpc = 0;
        match richtung {
            '>' => {
                if let Some((n, tr)) = anfrage_kennung(zeile) {
                    rpc = n;
                    letzter = n;
                    if let Some(p) = offen.get_mut(tr) {
                        *p = n;
                    }
                }
            }
            '<' => {
                let tr = crate::tachymeter::geocom::zerlege_antwort(zeile).map_or(0, |a| a.tr_id);
                rpc = usize::try_from(tr).ok().filter(|i| *i > 0).and_then(|i| offen.get(i).copied()).unwrap_or(letzter);
            }
            _ => {}
        }
        aus.push(Satz { zeit, richtung, zeile: zeile.to_string(), rpc });
    }
    Ok(aus)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schreibt_fortlaufend_und_ordnet_antworten_zu() {
        let p = std::env::temp_dir().join(format!("fb-rohlog-{}.log", std::process::id()));
        let _ = std::fs::remove_file(&p);
        for _ in 0..2 {
            let mut l = Rohlog::default();
            l.schreibe(Some(&p), '>', "%R1Q,2108,3:0,1");
            l.schreibe(Some(&p), '<', "%R1P,0,3:0,1,1.5,20.5");
        }
        let s = lies(&p).unwrap();
        assert_eq!(s.len(), 4);
        assert_eq!((s[1].richtung, s[1].rpc), ('<', 2108));
        let _ = std::fs::remove_file(&p);
    }
}
