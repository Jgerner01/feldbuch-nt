// Zweck:    Plattform-Schicht für Windows: COM-Ports (serialport), Dateidialoge (rfd), Windows-Anmeldeinformationen
//           (keyring), Töne (winmm) und das Öffnen von Dateien mit dem Standardprogramm.
// Hardware: Windows-PC/Toughpad mit COM-Ports (RS-232, USB-Seriell, Bluetooth-SPP)
// Autor:    Johann Gerner

use super::{Paritaet, PortInfo, PortListe, PortParameter, SeriellerPort, Stoppbits, Ton};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

// ── Serielle Schnittstellen ───────────────────────────────────────────────────

struct Port(Box<dyn serialport::SerialPort>);

impl Read for Port {
    fn read(&mut self, puffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(puffer)
    }
}

impl Write for Port {
    fn write(&mut self, daten: &[u8]) -> io::Result<usize> {
        self.0.write(daten)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl SeriellerPort for Port {
    fn setze_timeout(&mut self, timeout: Duration) {
        let _ = self.0.set_timeout(timeout);
    }

    fn leere_puffer(&mut self) {
        let _ = self.0.clear(serialport::ClearBuffer::All);
    }

    fn klonen(&self) -> io::Result<Box<dyn SeriellerPort>> {
        Ok(Box::new(Port(self.0.try_clone()?)))
    }
}

/// Öffnet einen COM-Port und setzt DTR/RTS wie angegeben.
pub fn oeffne_port(p: &PortParameter) -> Result<Box<dyn SeriellerPort>, String> {
    let datenbits = match p.datenbits {
        5 => serialport::DataBits::Five,
        6 => serialport::DataBits::Six,
        7 => serialport::DataBits::Seven,
        _ => serialport::DataBits::Eight,
    };
    let paritaet = match p.paritaet {
        Paritaet::Keine => serialport::Parity::None,
        Paritaet::Ungerade => serialport::Parity::Odd,
        Paritaet::Gerade => serialport::Parity::Even,
    };
    let stoppbits = match p.stoppbits {
        Stoppbits::Eins => serialport::StopBits::One,
        Stoppbits::Zwei => serialport::StopBits::Two,
    };
    let mut port = serialport::new(&p.name, p.baud)
        .data_bits(datenbits)
        .parity(paritaet)
        .stop_bits(stoppbits)
        .flow_control(serialport::FlowControl::None)
        .timeout(p.timeout)
        .open()
        .map_err(|e| format!("{}: {e}", p.name))?;
    // Steuerleitungen ausdrücklich setzen, wenn vorgegeben (das Original lässt sie aus)
    if let Some(dtr) = p.dtr {
        let _ = port.write_data_terminal_ready(dtr);
    }
    if let Some(rts) = p.rts {
        let _ = port.write_request_to_send(rts);
    }
    Ok(Box::new(Port(port)))
}

/// Alle COM-Ports, sortiert (COM2 vor COM10), mit Gerätename bzw. „Bluetooth“.
pub fn port_liste(_berechtigung_anfragen: bool) -> PortListe {
    let mut ports: Vec<PortInfo> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| {
            let info = match p.port_type {
                serialport::SerialPortType::UsbPort(u) => u.product.unwrap_or_else(|| "USB".into()),
                serialport::SerialPortType::BluetoothPort => "Bluetooth".into(),
                _ => String::new(),
            };
            let beschreibung = if info.is_empty() { p.port_name.clone() } else { format!("{} – {info}", p.port_name) };
            PortInfo { name: p.port_name, beschreibung }
        })
        .collect();
    ports.sort_by_key(|p| {
        let zahl: String = p.name.chars().filter(char::is_ascii_digit).collect();
        (p.name.trim_end_matches(|c: char| c.is_ascii_digit()).to_string(), zahl.parse::<u32>().unwrap_or(0))
    });
    PortListe { ports, hinweise: Vec::new() }
}

/// Öffnet die Bluetooth-Einstellungen von Windows.
pub fn bluetooth_einstellungen() -> Result<(), String> {
    std::process::Command::new("cmd")
        .args(["/C", "start", "", "ms-settings:bluetooth"])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Bluetooth-Einstellungen konnten nicht geöffnet werden: {e}"))
}

// ── Dateien ───────────────────────────────────────────────────────────────────

/// Dateidialog von Windows (rfd). Unter Android steht an derselben Stelle eine Auswahl im Programm.
pub struct Dateidialog(rfd::FileDialog);

impl Default for Dateidialog {
    fn default() -> Self {
        Self::new()
    }
}

impl Dateidialog {
    pub fn new() -> Self {
        Self(rfd::FileDialog::new())
    }

    pub fn set_title(self, titel: impl Into<String>) -> Self {
        Self(self.0.set_title(titel))
    }

    pub fn add_filter(self, name: impl Into<String>, endungen: &[impl ToString]) -> Self {
        Self(self.0.add_filter(name, endungen))
    }

    pub fn set_directory(self, ordner: impl AsRef<Path>) -> Self {
        Self(self.0.set_directory(ordner))
    }

    pub fn set_file_name(self, name: impl Into<String>) -> Self {
        Self(self.0.set_file_name(name))
    }

    pub fn pick_file(self) -> Option<PathBuf> {
        self.0.pick_file()
    }

    pub fn save_file(self) -> Option<PathBuf> {
        self.0.save_file()
    }

    pub fn pick_folder(self) -> Option<PathBuf> {
        self.0.pick_folder()
    }
}

/// Öffnet eine Datei mit dem Standardprogramm.
pub fn oeffne_datei(pfad: &Path) -> Result<(), String> {
    std::process::Command::new("cmd")
        .args(["/C", "start", ""])
        .arg(pfad)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Datei konnte nicht geöffnet werden: {e}"))
}

// ── Passwörter ────────────────────────────────────────────────────────────────

/// Passwort aus der Windows-Anmeldeinformationsverwaltung.
pub fn passwort_laden(dienst: &str, benutzer: &str) -> Option<String> {
    if benutzer.is_empty() {
        return None;
    }
    keyring::Entry::new(dienst, benutzer).ok()?.get_password().ok()
}

/// Speichert ein Passwort in der Windows-Anmeldeinformationsverwaltung.
pub fn passwort_speichern(dienst: &str, benutzer: &str, passwort: &str) -> anyhow::Result<()> {
    use anyhow::Context;
    if benutzer.is_empty() || passwort.is_empty() {
        return Ok(());
    }
    keyring::Entry::new(dienst, benutzer)?
        .set_password(passwort)
        .context("Passwort konnte nicht in Windows gespeichert werden")
}

// ── Töne ──────────────────────────────────────────────────────────────────────

/// Unter Windows erzeugt `grundlagen::ton` die Töne selbst (WAV bzw. Beep); hier nichts zu tun.
pub fn spiele_ton(_ton: Ton) {}

/// Unter Windows keine besondere Einrichtung.
pub fn richte_oberflaeche_ein(_ctx: &eframe::egui::Context) {}

/// Unter Windows ist der Dateidialog blockierend: nie ein nachzureichendes Ergebnis.
pub const fn dateiwahl_fertig(_titel: &str) -> bool {
    false
}

/// Zeigt ein Modulfenster als eigenes Fenster (Viewport). `inhalt` erhält mit `true`, dass der Benutzer das
/// Fenster schließen will (Schließen-Knopf der Titelleiste).
pub fn zeige_viewport(
    ctx: &eframe::egui::Context,
    id: eframe::egui::ViewportId,
    builder: eframe::egui::ViewportBuilder,
    mut inhalt: impl FnMut(&mut eframe::egui::Ui, bool),
) {
    ctx.show_viewport_immediate(id, builder, |ui, _klasse| {
        let schliessen = ui.ctx().input(|i| i.viewport().close_requested());
        inhalt(ui, schliessen);
    });
}
