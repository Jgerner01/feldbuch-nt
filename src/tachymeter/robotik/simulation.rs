// Zweck:    Simuliertes iCR70 für Entwicklung und Tests ohne Gerät (Programmstart mit --icr70-simulation)
// Hardware: keine
// Autor:    Johann Gerner

use std::collections::VecDeque;
use std::f64::consts::{PI, TAU};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::leitung::Leitung;
use super::{rpc, stillstand};

/// Argument, mit dem das simulierte Gerät benutzt wird.
pub const ARGUMENT: &str = "--icr70-simulation";

pub fn eingeschaltet() -> bool {
    std::env::args().any(|a| a == ARGUMENT)
}

/// Zustand des simulierten Geräts und seiner Umgebung.
pub struct Welt {
    pub hz: f64,
    pub v: f64,
    /// Prisma (örtlich, m).
    pub prisma: [f64; 3],
    pub sichtbar: bool,
    /// Fensterbreite, in der ATR das Ziel ohne Suche findet [rad].
    pub atr_feld: f64,
    /// ATR eingeschaltet (nach dem Einschalten des Geräts aus).
    pub atr: bool,
    pub lock: bool,
    pub eingerastet: bool,
    pub laser: bool,
    pub edm: i32,
    pub prismenkonstante: f64,
    /// Keine Strecke im Gerät (nach TMC_DoMeasure „3“ bis zur nächsten Messung).
    pub strecke_geloescht: bool,
    /// Wie vermutlich am iCR70 nach der LOCK-Taste: Anhalten/Löschen der Messung (2008 „3“), ein anderes als das
    /// Trackingprogramm (2020), Zieltyp, Prismentyp, Prismenkonstante und Laser beenden den LOCK.
    pub lock_empfindlich: bool,
    pub drehung: [f64; 2],
    pub echo: bool,
    pub unterbrochen: bool,
    /// Prisma geht und steht abwechselnd (Vorführung in der Oberfläche).
    pub bewegt: bool,
    /// Befehle, die keine Antwort liefern (Tests).
    pub stumm: Vec<i32>,
    /// Das Gerät beantwortet nichts, die Leitung bleibt offen (iCR70 nach der LOCK-Taste).
    pub schweigt: bool,
    /// Befehle, die das Gerät mit diesem Returncode ablehnt (Tests).
    pub abgelehnt: Vec<(i32, i32)>,
    /// Laufzeit je Befehl und verkehrte Drehrichtung (Tests).
    pub verzoegerung: Duration,
    pub verkehrt: bool,
    motor_modus: i32,
    /// Alle empfangenen Befehle (nur Tests).
    pub protokoll: Vec<String>,
    /// Wird genau einmal vor der nächsten Antwort gesendet (verspätete Antwort, Tests).
    pub stoerzeile: Option<String>,
    start: Instant,
    zuletzt: Instant,
}

impl Default for Welt {
    fn default() -> Self {
        let jetzt = Instant::now();
        Self {
            hz: 0.25,
            v: PI / 2.0,
            prisma: [5.0, 19.0, 0.4],
            sichtbar: true,
            atr_feld: 0.02,
            atr: false,
            lock: false,
            eingerastet: false,
            laser: false,
            edm: 3,
            prismenkonstante: 0.0,
            strecke_geloescht: false,
            lock_empfindlich: false,
            drehung: [0.0; 2],
            echo: true,
            unterbrochen: false,
            bewegt: false,
            stumm: Vec::new(),
            schweigt: false,
            abgelehnt: Vec::new(),
            verzoegerung: Duration::ZERO,
            verkehrt: false,
            motor_modus: 0,
            protokoll: Vec::new(),
            stoerzeile: None,
            start: jetzt,
            zuletzt: jetzt,
        }
    }
}

impl Welt {
    /// (Hz, V, Schrägstrecke) zum Prisma [rad, rad, m].
    pub fn polar(&self) -> (f64, f64, f64) {
        let [x, y, z] = self.prisma;
        let s = stillstand::abstand(self.prisma, [0.0; 3]);
        (x.atan2(y).rem_euclid(TAU), (z / s).acos(), s)
    }

    fn im_fenster(&self, hz: f64, v: f64) -> bool {
        let (z_hz, z_v, _) = self.polar();
        let d = (z_hz - self.hz + PI).rem_euclid(TAU) - PI;
        self.sichtbar && d.abs() <= hz && (z_v - self.v).abs() <= v
    }

    fn aufs_ziel(&mut self) {
        let (hz, v, _) = self.polar();
        (self.hz, self.v) = (hz, v);
    }

    fn fortschreiben(&mut self) {
        let jetzt = Instant::now();
        let dt = (jetzt - self.zuletzt).as_secs_f64();
        self.zuletzt = jetzt;
        self.hz = (self.hz + self.drehung[0] * dt).rem_euclid(TAU);
        self.v = (self.v + self.drehung[1] * dt).clamp(0.1, PI - 0.1);
        if self.bewegt {
            // 20 s gehen, 10 s stehen (auf einem Kreis von 1 m Radius)
            let t = (jetzt - self.start).as_secs_f64();
            let w = ((t / 30.0).floor() * 20.0 + (t % 30.0).min(20.0)) * 0.3;
            self.prisma = [1.0 + w.sin(), 4.0 + w.cos(), 0.1];
        }
        if self.eingerastet && self.sichtbar {
            self.aufs_ziel();
        }
    }

    fn antworte(&mut self, nr: i32, p: &str) -> (i32, String) {
        let z: Vec<f64> = p.split(',').map(|t| t.trim().parse().unwrap_or(0.0)).collect();
        let w = |i: usize| z.get(i).copied().unwrap_or(0.0);
        let ok = || (0, String::new());
        let im_feld = self.im_fenster(self.atr_feld, self.atr_feld);
        if let Some(a) = self.abgelehnt.iter().find(|a| a.0 == nr) {
            return (a.1, String::new());
        }
        let stoert = match nr {
            2008 => w(0) as i32 == 3,
            2020 => !matches!(w(0) as i32, 6 | 7),
            17021 | 2024 | 1004 | rpc::SET_PRISM_TYPE => true,
            _ => false,
        };
        if self.lock_empfindlich && stoert {
            self.lock = false;
            self.eingerastet = false;
        }
        match nr {
            rpc::MOT_START => {
                self.motor_modus = w(0) as i32;
                ok()
            }
            rpc::MOT_VELOCITY if self.motor_modus != 1 => (1794, String::new()),
            rpc::SET_PRISM_TYPE => {
                self.prismenkonstante = match w(0) as i32 {
                    1 => 0.0175,
                    2 => 0.0344,
                    3 => 0.0231,
                    _ => 0.0,
                };
                ok()
            }
            rpc::GET_PRISM_TYPE => (0, "0".into()),
            rpc::SW_VERSION => (0, "8,20,0".into()),
            rpc::INSTRUMENT_NO => (0, "999999".into()),
            rpc::INSTRUMENT_NAME => (0, "\"SIMULATION iCR70\"".into()),
            rpc::CHECK_POWER => (0, "76,1,0".into()),
            rpc::SET_LOCK => {
                self.lock = w(0) != 0.0;
                self.eingerastet &= self.lock;
                ok()
            }
            rpc::GET_LOCK => (0, i32::from(self.lock).to_string()),
            // Wie am Gerät: ATR einschalten stellt einen aktiven LOCK-Modus zurück auf ATR
            rpc::SET_ATR => {
                self.atr = w(0) != 0.0;
                self.lock = false;
                self.eingerastet = false;
                ok()
            }
            rpc::GET_ATR => (0, i32::from(self.atr).to_string()),
            rpc::GET_LOCK_STATUS => (0, if !self.eingerastet { "0" } else if self.sichtbar { "1" } else { "2" }.to_string()),
            rpc::LOCK_IN if self.lock && im_feld => {
                self.eingerastet = true;
                ok()
            }
            rpc::FINE_ADJUST | rpc::SEARCH if !self.atr && !self.lock => (8714, String::new()),
            rpc::FINE_ADJUST | rpc::SEARCH => {
                let fenster = |x: f64| (x / 2.0).max(self.atr_feld);
                if self.im_fenster(fenster(w(0)), fenster(w(1))) {
                    self.aufs_ziel();
                    ok()
                } else {
                    (8710, String::new())
                }
            }
            rpc::PS_SEARCH_NEXT if self.sichtbar => {
                self.aufs_ziel();
                ok()
            }
            rpc::LOCK_IN | rpc::PS_SEARCH_NEXT => (8710, String::new()),
            rpc::POSITION => {
                (self.hz, self.v) = (w(0), w(1));
                ok()
            }
            rpc::MOT_VELOCITY => {
                let k = if self.verkehrt { -1.0 } else { 1.0 };
                self.drehung = [k * w(0), k * w(1)];
                ok()
            }
            rpc::MOT_STOP => {
                self.drehung = [0.0; 2];
                self.motor_modus = 0;
                ok()
            }
            2003 => (0, format!("{},{},0.0001,1,0.00002,-0.00003,0.0001,1,0", self.hz, self.v)),
            2107 => (0, format!("{},{}", self.hz, self.v)),
            2008 => {
                self.strecke_geloescht = w(0) as i32 == 3;
                ok()
            }
            2108 if im_feld && !self.strecke_geloescht => (0, format!("{:.10},{:.10},{:.5}", self.hz, self.v, self.polar().2)),
            2108 => (1285, format!("{:.10},{:.10},0", self.hz, self.v)),
            2167 => (0, format!("{},{},0.0001,0.00002,-0.00003,0.0001,{:.5},1", self.hz, self.v, self.polar().2)),
            2020 => {
                self.edm = w(0) as i32;
                ok()
            }
            2021 => (0, self.edm.to_string()),
            2023 => (0, self.prismenkonstante.to_string()),
            2024 => {
                self.prismenkonstante = w(0);
                ok()
            }
            2029 => (0, "6.58e-7,1013.25,15.0,10.0".into()),
            1004 => {
                self.laser = w(0) != 0.0;
                ok()
            }
            _ => ok(),
        }
    }
}

pub type GeteilteWelt = Arc<Mutex<Welt>>;

pub struct SimLeitung {
    welt: GeteilteWelt,
    antworten: VecDeque<String>,
}

impl SimLeitung {
    pub fn neu(welt: GeteilteWelt) -> Self {
        Self { welt, antworten: VecDeque::new() }
    }
}

impl Leitung for SimLeitung {
    fn senden(&mut self, zeile: &str) -> Result<(), String> {
        let pause = self.welt.lock().map_or(Duration::ZERO, |w| w.verzoegerung);
        std::thread::sleep(pause);
        let mut w = self.welt.lock().map_err(|_| "Simulation gesperrt")?;
        if w.unterbrochen {
            return Err("Simulation: Verbindung unterbrochen".into());
        }
        w.fortschreiben();
        if cfg!(test) {
            w.protokoll.push(zeile.to_string());
        }
        let Some((kopf, p)) = zeile.trim().strip_prefix("%R1Q,").and_then(|r| r.split_once(':')) else {
            return Ok(());
        };
        let (nr, tr) = kopf.split_once(',').unwrap_or((kopf, "0"));
        let nr: i32 = nr.trim().parse().unwrap_or(-1);
        if w.stumm.contains(&nr) || w.schweigt {
            return Ok(());
        }
        if let Some(z) = w.stoerzeile.take() {
            self.antworten.push_back(z);
        }
        let (rc, daten) = w.antworte(nr, p);
        let tr = if w.echo { tr } else { "0" };
        self.antworten.push_back(format!("%R1P,0,{tr}:{rc}{}{daten}", if daten.is_empty() { "" } else { "," }));
        Ok(())
    }

    fn empfangen(&mut self, wartezeit: Duration) -> Result<Option<String>, String> {
        if self.welt.lock().is_ok_and(|w| w.unterbrochen) {
            return Err("Simulation: Verbindung unterbrochen".into());
        }
        if let Some(z) = self.antworten.pop_front() {
            return Ok(Some(z));
        }
        std::thread::sleep(wartezeit);
        Ok(None)
    }
}
