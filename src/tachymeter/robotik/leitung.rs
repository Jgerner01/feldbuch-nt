// Zweck:    Transport der GeoCOM-Zeilen: serielle Schnittstelle oder simuliertes Gerät
// Hardware: Bluetooth-SPP
// Autor:    Johann Gerner

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::tachymeter::verbindung::{Ereignis, SeriellEinstellung, Verbindung};

pub trait Leitung: Send {
    fn senden(&mut self, zeile: &str) -> Result<(), String>;
    /// Nächste Zeile; `None` nach Ablauf der Wartezeit, `Err` bei unterbrochener Verbindung.
    fn empfangen(&mut self, wartezeit: Duration) -> Result<Option<String>, String>;
}

/// Öffnet die Leitung (auch erneut nach einem Abbruch).
pub type Oeffner = Box<dyn FnMut() -> Result<Box<dyn Leitung>, String> + Send>;

pub struct SeriellLeitung {
    verbindung: Verbindung,
    rx: Receiver<Ereignis>,
}

impl SeriellLeitung {
    pub fn oeffne(e: &SeriellEinstellung) -> Result<Self, String> {
        let mut verbindung = Verbindung::default();
        let rx = verbindung.abonnieren();
        verbindung.verbinden(e)?;
        Ok(Self { verbindung, rx })
    }
}

impl Leitung for SeriellLeitung {
    fn senden(&mut self, zeile: &str) -> Result<(), String> {
        self.verbindung.senden(zeile)
    }

    fn empfangen(&mut self, wartezeit: Duration) -> Result<Option<String>, String> {
        let ende = Instant::now() + wartezeit;
        loop {
            match self.rx.recv_timeout(ende.saturating_duration_since(Instant::now())) {
                Ok(Ereignis::Zeile(z)) => return Ok(Some(z)),
                Ok(Ereignis::Getrennt) | Err(RecvTimeoutError::Disconnected) => return Err("Verbindung unterbrochen".into()),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => return Ok(None),
            }
        }
    }
}
