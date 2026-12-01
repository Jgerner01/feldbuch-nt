// Zweck:    GeoCOM-Befehle und Fehlertexte für Motor, ATR, LOCK und Suche
// Hardware: Leica iCON iCR70
// Autor:    Johann Gerner

use crate::tachymeter::geocom;

pub const NULL_PROC: i32 = 0;
pub const SW_VERSION: i32 = 110;
pub const GET_LOCK_STATUS: i32 = 6021;
pub const MOT_START: i32 = 6001;
pub const MOT_STOP: i32 = 6002;
pub const MOT_VELOCITY: i32 = 6004;
pub const LOCK_IN: i32 = 9013;
pub const POSITION: i32 = geocom::RPC_AUT_MAKE_POSITIONING;
pub const SEARCH: i32 = 9029;
pub const FINE_ADJUST: i32 = 9037;
pub const PS_ENABLE_RANGE: i32 = 9048;
pub const PS_SEARCH_NEXT: i32 = 9051;
pub const SET_ATR: i32 = 18005;
pub const GET_ATR: i32 = 18006;
pub const SET_LOCK: i32 = 18007;
pub const GET_LOCK: i32 = 18008;
pub const INSTRUMENT_NO: i32 = 5003;
pub const INSTRUMENT_NAME: i32 = 5004;
pub const CHECK_POWER: i32 = 5039;

/// Antwort von MOT_ReadLockStatus.
pub const LOCKED_IN: i32 = 1;
pub const PREDICTION: i32 = 2;

/// Steuerart des Motors für manuelles Drehen (MOT_OCONST) und normales Anhalten.
pub const MOT_OCONST: &str = "1";
/// Motorregler für Handbedienung (MOT_MANUPOS).
pub const MOT_MANUPOS: &str = "2";
pub const MOT_NORMAL: &str = "0";

/// Funktion am Gerät nicht verfügbar (z. B. nicht freigeschaltet).
pub const RC_NICHT_VERFUEGBAR: i32 = 27;

/// Prismentyp setzen (überschreibt die Prismenkonstante) und lesen.
pub const SET_PRISM_TYPE: i32 = 17008;
pub const GET_PRISM_TYPE: i32 = 17009;

/// Leica-Prismentyp mit dieser Konstante (Rund, Mini, Folie, 360°, Mini 360°, MPR122) als Parameter von `SET_PRISM_TYPE`.
pub fn prismentyp(konstante_mm: f64) -> Option<i32> {
    [(0, 0.0), (1, 17.5), (2, 34.4), (3, 23.1), (7, 30.0), (12, 28.1)].into_iter().find(|t| (t.1 - konstante_mm).abs() < 0.05).map(|t| t.0)
}

/// Befehle, bei denen sich das Instrument bewegt (lange Wartezeit, abbrechbar).
pub fn ist_lang(rpc: i32) -> bool {
    matches!(rpc, LOCK_IN | POSITION | SEARCH | FINE_ADJUST | PS_SEARCH_NEXT)
}

/// Klartext eines Returncodes (ATR/Motor, sonst die allgemeine Liste).
pub fn fehler_text(rc: i32) -> String {
    let t = match rc {
        6 => "Zeitüberschreitung im Gerät",
        8704 => "Position nicht erreicht (Zeit)",
        8705 => "Positionieren nicht möglich (Anschlag)",
        8706 => "Winkelfehler",
        8707 => "Motorfehler",
        8708 => "Position nicht genau erreicht",
        8709 => "Fehler bei der Ablagemessung",
        8710 => "Kein Ziel gefunden",
        8711 => "Mehrere Ziele im Sichtfeld",
        8712 => "Schlechte Umgebungsbedingungen (Sonne, Hitzeflimmern, Verschmutzung)",
        8713 => "Fehler bei der Zielerfassung",
        8714 => "Zielerfassung nicht eingeschaltet",
        8715 => "ATR-Kalibrierung fehlgeschlagen",
        8716 => "Ziel nicht genau genug erfasst",
        8720 => "Kein Suchbereich festgelegt",
        8723 => "Drehung nicht möglich (Seitendeckel)",
        8725 => "LOCK nicht erlaubt",
        // Am iCR70 echte Kommunikationsfehler, keine BAP-Hinweise
        3079 => "Versionen von Programm und Gerät passen nicht zusammen",
        3080 => "Gerät kann die Parameter nicht lesen",
        3081 => "Befehl am Gerät unbekannt",
        _ => geocom::return_code_text(rc),
    };
    if t.is_empty() { format!("GRC={rc} (Bedeutung unbekannt)") } else { format!("GRC={rc} {t}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fehler_im_klartext() {
        assert!(fehler_text(8710).contains("Kein Ziel"));
        assert!(fehler_text(1294).contains("SIGNAL"));
        assert!(fehler_text(27).contains("freigeschaltet"));
        assert!(fehler_text(1794).contains("Geschwindigkeitsmodus"));
        assert!(fehler_text(99_999).contains("unbekannt"));
    }
}
