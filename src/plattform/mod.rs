// Zweck:    Plattform-Schicht: alles, was unter Windows und Android verschieden ist. Serielle Schnittstellen
//           (Windows: COM-Ports; Android: Bluetooth-SPP, USB-CDC und USB-Seriell-Adapter), Dateiauswahl,
//           Öffnen von Dateien, Passwortablage, Töne und die Einrichtung der Oberfläche.
// Hardware: Tachymeter und GNSS-Empfänger über RS-232, USB oder Bluetooth-SPP
// Autor:    Johann Gerner

use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;

#[cfg(target_os = "android")]
pub mod android;
#[cfg(target_os = "android")]
pub use android::{
    Dateidialog, bluetooth_einstellungen, dateiwahl_fertig, zeige_viewport, oeffne_datei, oeffne_port, passwort_laden, passwort_speichern, port_liste,
    richte_oberflaeche_ein, spiele_ton,
};

#[cfg(not(target_os = "android"))]
mod desktop;
#[cfg(not(target_os = "android"))]
pub use desktop::{
    Dateidialog, bluetooth_einstellungen, dateiwahl_fertig, zeige_viewport, oeffne_datei, oeffne_port, passwort_laden, passwort_speichern, port_liste,
    richte_oberflaeche_ein, spiele_ton,
};

/// Läuft das Programm unter Android?
pub const ANDROID: bool = cfg!(target_os = "android");

/// Parität einer seriellen Verbindung.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paritaet {
    Keine,
    Ungerade,
    Gerade,
}

/// Stoppbits (1,5 wird als 2 behandelt).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stoppbits {
    Eins,
    Zwei,
}

/// Parameter zum Öffnen einer seriellen Schnittstelle.
#[derive(Clone, Debug, PartialEq)]
pub struct PortParameter {
    /// Windows: `COM7`; Android: `bt:AA:BB:CC:DD:EE:FF` oder `usb:VID:PID` (hexadezimal)
    pub name: String,
    pub baud: u32,
    /// 5 bis 8
    pub datenbits: u8,
    pub paritaet: Paritaet,
    pub stoppbits: Stoppbits,
    /// Steuerleitungen; `None` = Voreinstellung des Treibers (unter Android: gesetzt)
    pub dtr: Option<bool>,
    pub rts: Option<bool>,
    /// Lese-Timeout: danach liefert `read` den Fehler `TimedOut`.
    pub timeout: Duration,
}

impl PortParameter {
    /// 8N1, Steuerleitungen wie vom Treiber vorgegeben.
    pub fn einfach(name: &str, baud: u32, timeout: Duration) -> Self {
        Self {
            name: name.to_string(),
            baud,
            datenbits: 8,
            paritaet: Paritaet::Keine,
            stoppbits: Stoppbits::Eins,
            dtr: None,
            rts: None,
            timeout,
        }
    }
}

/// Offene serielle Schnittstelle. `read` liefert nach dem Timeout `ErrorKind::TimedOut`.
pub trait SeriellerPort: Read + Write + Send {
    /// Neuer Lese-/Schreib-Timeout.
    fn setze_timeout(&mut self, timeout: Duration);
    /// Verwirft noch nicht gelesene Empfangsdaten.
    fn leere_puffer(&mut self);
    /// Zweiter Zugriff auf dieselbe Verbindung (z. B. eigener Schreib-Thread).
    fn klonen(&self) -> std::io::Result<Box<dyn SeriellerPort>>;
}

/// Eine angebotene Schnittstelle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortInfo {
    /// Kennung zum Öffnen (wird in den Einstellungen gespeichert).
    pub name: String,
    /// Anzeige, z. B. `COM7 – Bluetooth` oder `Bluetooth TS16`.
    pub beschreibung: String,
}

/// Gefundene Schnittstellen und Hinweise (z. B. fehlende Berechtigung, Bluetooth ausgeschaltet).
#[derive(Clone, Debug, Default)]
pub struct PortListe {
    pub ports: Vec<PortInfo>,
    pub hinweise: Vec<String>,
}

/// Ist `name` eine Kennung, die sich auf dieser Plattform öffnen lässt? Windows: `COM…`;
/// Android: `bt:…` (Bluetooth-SPP) oder `usb:…` (USB-Seriell).
pub fn port_gueltig(name: &str) -> bool {
    let praefixe: &[&str] = if ANDROID { &["bt:", "usb:"] } else { &["COM"] };
    praefixe.iter().any(|p| name.len() > p.len() && name.get(..p.len()).is_some_and(|a| a.eq_ignore_ascii_case(p)))
}

/// Anzeigetext einer Schnittstelle aus der Liste; unbekannte zeigen ihre Kennung.
pub fn port_anzeige(ports: &[PortInfo], name: &str) -> String {
    ports.iter().find(|p| p.name == name).map_or_else(|| name.to_string(), |p| p.beschreibung.clone())
}

/// Töne des Programms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ton {
    /// Messung erfolgreich
    Bestaetigung,
    /// Messung fehlgeschlagen
    Fehler,
    /// kurzer Annäherungston der Absteckung
    Klick,
    /// GNSS: Fix erreicht
    Fix,
    /// GNSS: Fix verloren
    Verloren,
    /// GNSS: Messung fertig
    Fertig,
}

/// Ordner für Projekte, wenn noch keiner gewählt ist: Windows `Dokumente\Feldbuch`, Android der für den PC
/// sichtbare App-Speicher (`Android/data/<Paket>/files/Projekte`).
pub fn projekt_basis() -> PathBuf {
    #[cfg(target_os = "android")]
    {
        android::projekt_basis()
    }
    #[cfg(not(target_os = "android"))]
    {
        std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Documents").join("Feldbuch")
    }
}
