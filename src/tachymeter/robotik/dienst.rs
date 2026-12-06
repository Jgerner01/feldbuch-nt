// Zweck:    InstrumentService des iCR70: eigener Thread, genau ein offener Befehl mit Transaktionsnummer, Zustandsautomat
//           Suchen – Einrasten – Verfolgen – erneut Suchen, Messen im Stillstand, Anfahren, Joystick, Wiederverbinden
// Hardware: Leica iCON iCR70 (GeoCOM)
// Autor:    Johann Gerner

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use super::leitung::{Leitung, Oeffner};
use super::rohlog::Rohlog;
use super::rpc;
use super::stillstand::{Stillstand, abstand, lokal};
use crate::daten::messprotokoll::ROH_TRENNER;
use crate::tachymeter::einrichtung::Vorgabe;
use crate::tachymeter::geocom::{self, Antwort};
use crate::tachymeter::konfiguration::MessModus;
use crate::tachymeter::messung::{MessungsTyp, TachymeterMessung};

/// Wartezeit auf kurze Befehle, Messungen und Befehle mit Bewegung.
const ZEIT_KURZ: Duration = Duration::from_secs(4);
const ZEIT_MESSEN: Duration = Duration::from_secs(12);
const ZEIT_LANG: Duration = Duration::from_secs(60);
/// Nach „Stopp“ muss der laufende Befehl in dieser Zeit antworten, sonst wird neu verbunden.
const ZEIT_STOPP: Duration = Duration::from_secs(6);
/// Takt der laufenden Messung (höchstens 5 Hz) und der Abfragen im Ruhezustand.
const TAKT: Duration = Duration::from_millis(200);
const TAKT_WINKEL: Duration = Duration::from_millis(400);
const TAKT_HERZSCHLAG: Duration = Duration::from_secs(3);
const TAKT_AKKU: Duration = Duration::from_secs(60);
const TAKT_JOYSTICK: Duration = Duration::from_millis(100);
const WARTEN_NEU_VERBINDEN: Duration = Duration::from_secs(3);
/// So lange darf das Gerät schweigen, ohne dass die Leitung geschlossen wird (LOCK-Taste: Prismensuche am iCR70).
const WARTEN_GERAET: Duration = Duration::from_secs(30);
/// Wartezeit auf das Wiederauftauchen des Ziels.
const WARTEN_WIEDER: Duration = Duration::from_secs(5);
/// Höchstens so lange wird auf Stillstand bzw. nach dem Anfahren auf das Prisma gewartet.
const WARTEN_STILLSTAND: Duration = Duration::from_secs(15);
const WARTEN_PRISMA: Duration = Duration::from_secs(60);
/// Suchfenster (Hz, V) [rad] um die letzte bzw. die Sollrichtung und Suchbereich der Feinanzielung.
const FENSTER: &str = "0.3,0.2,0";
const FEINSUCHE: &str = "0.05,0.05,0";
/// Joystick: ohne neuen Wert hält das Instrument nach dieser Zeit an.
const JOYSTICK_GUELTIG: Duration = Duration::from_millis(400);
/// Anfahren über die Motorgeschwindigkeit (Ersatz für 9027): größte und kleinste Geschwindigkeit [rad/s], Verstärkung
/// [1/s] (klein wegen der Funklaufzeit), Zielgenauigkeit [rad] (rund 1,3 cgon), Zeitlimit.
const FAHRT_MAX: f64 = 0.3;
const FAHRT_MIN: f64 = 0.0006;
const FAHRT_VERSTAERKUNG: f64 = 1.2;
const FAHRT_GENAU: f64 = 0.0002;
const FAHRT_ZEIT: Duration = Duration::from_secs(60);
/// Vergrößert sich der Abstand zum Ziel um diesen Betrag [rad], dreht das Instrument falsch und wird angehalten.
const FAHRT_FALSCH: f64 = 0.1;
/// Abstand zu Zenit und Nadir, in den nicht gefahren wird [rad].
const FAHRT_STEIL: f64 = 0.2;
/// Zulässige Abweichung der Prismenkonstante am Gerät [mm].
const PRISMA_TOLERANZ_MM: f64 = 0.05;
/// Meldung, wenn ein Steuerbefehl für ATR/LOCK mit GRC 27 abgelehnt wird.
fn lock_fehlt(nr: i32) -> String {
    let name = match nr {
        rpc::FINE_ADJUST => "Feinanzielung",
        rpc::SET_LOCK => "LOCK einschalten",
        rpc::LOCK_IN => "Einrasten",
        rpc::SEARCH => "Suche im Fenster",
        rpc::PS_SEARCH_NEXT => "Rundumsuche",
        _ => "ATR/LOCK",
    };
    format!(
        "Das Gerät lehnt RPC {nr} ({name}) mit GRC 27 ab (Funktion nicht verfügbar). ATR/LOCK über GeoCOM ist so nicht \
         möglich – vermutlich fehlt die GeoCOM-Robotik-Freischaltung (Lizenzen am Instrument bzw. beim Leica-Händler prüfen). \
         Ausweg: LOCK-Taste am Instrument drücken und mit laufender Streckenmessung arbeiten."
    )
}
/// Bewegung, ab der das Prisma nicht als untätig gilt [m].
const BEWEGUNG_M: f64 = 0.3;
/// Sprungwarnung: Grundbetrag [m] und größte Gehgeschwindigkeit [m/s].
const SPRUNG_GRUND_M: f64 = 1.0;
const SPRUNG_TEMPO: f64 = 2.0;
/// EDM-Programm der laufenden Messung (dynamisch, sonst Standard).
const EDM_LAUFEND: i32 = 7;
const EDM_LAUFEND_ERSATZ: i32 = 6;
const GON_ZU_RAD: f64 = std::f64::consts::PI / 200.0;
/// Plätze in `Werk::naechste`.
const T_VERFOLGEN: usize = 0;
const T_WINKEL: usize = 1;
const T_NEIGUNG: usize = 2;
const T_HERZSCHLAG: usize = 3;
const T_AKKU: usize = 4;
const T_JOYSTICK: usize = 5;
const T_ZUSATZ: usize = 6;
const T_TASTE: usize = 7;
const PLAETZE: usize = 8;
/// So oft wird im Ruhezustand geprüft, ob am Instrument LOCK (LOCK-Taste) eingeschaltet wurde.
const TAKT_TASTE: Duration = Duration::from_secs(1);
/// So lange darf das Einrasten nach MOT_LockIn dauern.
const WARTEN_EINRASTEN: Duration = Duration::from_secs(3);
/// Ein Wert der laufenden Messung, der höchstens so alt ist, wird beim Messen ohne neue Abfrage übernommen.
const LIVE_HOECHSTALTER: Duration = Duration::from_millis(300);
/// Atmosphäre, EDM-Programm und Prismenkonstante werden zwischengespeichert und in diesem Takt nachgelesen
/// (falls jemand sie am Instrument von Hand ändert).
const TAKT_ZUSATZ: Duration = Duration::from_secs(120);
/// Zusatzdaten, die nicht je Messung gelesen werden.
const ZUSATZ_FEST: [i32; 3] = [geocom::RPC_TMC_GET_ATM_CORR, geocom::RPC_TMC_GET_EDM_MODE, geocom::RPC_TMC_GET_PRISM_CORR];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Zustand {
    #[default]
    Getrennt,
    Verbindet,
    Ruhe,
    Sucht,
    Eingerastet,
    Vorhersage,
    Misst,
    Faehrt,
    Joystick,
    Pause,
}

impl Zustand {
    pub fn text(self) -> &'static str {
        match self {
            Self::Getrennt => "getrennt",
            Self::Verbindet => "verbindet …",
            Self::Ruhe => "LOCK aus",
            Self::Sucht => "sucht …",
            Self::Eingerastet => "LOCK",
            Self::Vorhersage => "Ziel verdeckt",
            Self::Misst => "misst …",
            Self::Faehrt => "fährt …",
            Self::Joystick => "Joystick",
            Self::Pause => "LOCK (Tracking angehalten)",
        }
    }
}

/// Letzter Wert der laufenden Messung [gon, gon, m].
#[derive(Clone, Debug)]
pub struct Live {
    pub hz: f64,
    pub v: f64,
    pub s: f64,
    pub zeit: Instant,
}

/// Momentaufnahme für die Oberfläche.
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub zustand: Zustand,
    pub verbunden: bool,
    pub meldung: String,
    pub warnung: Option<String>,
    pub live: Option<Live>,
    pub winkel: Option<(f64, f64)>,
    /// (Quer, Längs) [rad]
    pub neigung: Option<((f64, f64), Instant)>,
    pub akku: Option<i32>,
    pub geraet: String,
    pub hat_lock: bool,
    /// Das Gerät hat ATR/LOCK als nicht verfügbar gemeldet (GRC 27).
    pub lock_gesperrt: bool,
    /// Zielverfolgung ist eingeschaltet (auch während einer Suche).
    pub verfolgt: bool,
    pub neu_verbinden: bool,
}

#[derive(Clone, Debug)]
pub struct Optionen {
    pub vorgabe: Vorgabe,
    /// Prisma: Streckenmessung läuft ständig, „Messen“ übernimmt den aktuellen Wert.
    pub dauermessung: bool,
    pub atr_vor_messung: bool,
    pub stillstand_warten: bool,
    pub stillstand_lage_mm: f64,
    pub stillstand_hoehe_mm: f64,
    pub anzahl: usize,
    pub weiterverfolgen: bool,
    pub sprungwarnung: bool,
    pub pause_nach: Duration,
    pub winkel_lesen: bool,
    pub neigung_lesen: bool,
    pub rohlog: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub enum Auftrag {
    /// Messung mit Zielhöhe [m].
    Messen(f64),
    /// Anliegende Messdaten mit Zielhöhe [m] speichern, ohne eine Messung auszulösen.
    Uebernehmen(f64),
    /// Richtung [gon]; danach ggf. das Prisma um diese Richtung suchen und einrasten.
    Anfahren { hz: f64, v: f64, suchen: bool },
    Modus(MessModus),
    Laser(bool),
    AtrZielen,
    /// Sucht im Fenster (ggf. rundum) und rastet ein.
    Einrasten { rundum: bool },
    LockAus,
    Fortsetzen,
    Roh(String),
    Pruefung,
    /// Beobachtet, was die LOCK-Taste am Instrument bewirkt (mit Angabe, ob iCON läuft).
    TastenTest { icon_laeuft: bool },
}

/// Meldungen an die Oberfläche.
#[derive(Debug)]
pub enum Meldung {
    Verbunden(String),
    VerbindenFehler(String),
    Getrennt,
    Zeile(String),
    RohAntwort(i32, String),
    Messung(Box<Result<TachymeterMessung, String>>),
    Anfahren(Result<String, String>),
    Modus(Result<MessModus, String>),
    Laser(Result<bool, String>),
    ZielVerloren,
    Pruefbericht(String),
}

struct Geteilt {
    status: Mutex<Status>,
    optionen: Mutex<Optionen>,
    joystick: Mutex<Option<(f64, f64, Instant)>>,
    stopp: AtomicBool,
    ende: AtomicBool,
    offen: AtomicUsize,
    /// Zeitpunkt, zu dem die Oberfläche die letzte Messung angefordert hat (für das Rohprotokoll).
    angefordert: Mutex<Option<Instant>>,
}

fn sperre<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Debug)]
enum Fehler {
    Rc(i32),
    Zeit(i32),
    Leitung(String),
    Abbruch,
    Text(String),
    /// Ein ATR/LOCK-Steuerbefehl (RPC) wurde mit GRC 27 abgelehnt.
    Gesperrt(i32),
}

impl Fehler {
    fn text(&self) -> String {
        match self {
            Self::Rc(rc) => rpc::fehler_text(*rc),
            Self::Gesperrt(nr) => lock_fehlt(*nr),
            Self::Zeit(n) => format!("keine Antwort des Geräts (RPC {n})"),
            Self::Leitung(t) | Self::Text(t) => t.clone(),
            Self::Abbruch => "abgebrochen".into(),
        }
    }
}

/// Fehler, nach denen nicht mit dem nächsten Suchschritt weitergemacht werden darf.
fn ist_hart(e: &Fehler) -> bool {
    matches!(e, Fehler::Leitung(_) | Fehler::Abbruch | Fehler::Gesperrt(_))
}

/// Griff der Oberfläche auf den Dienst.
pub struct Dienst {
    auftraege: Sender<Auftrag>,
    meldungen: Receiver<Meldung>,
    fertig: Receiver<()>,
    geteilt: Arc<Geteilt>,
}

impl Dienst {
    pub fn starte(oeffner: Oeffner, optionen: Optionen) -> Self {
        let (auftraege, rx) = mpsc::channel();
        let (tx, meldungen) = mpsc::channel();
        let (tx_fertig, fertig) = mpsc::channel();
        let geteilt = Arc::new(Geteilt {
            status: Mutex::new(Status { zustand: Zustand::Verbindet, ..Status::default() }),
            optionen: Mutex::new(optionen),
            joystick: Mutex::new(None),
            stopp: AtomicBool::new(false),
            ende: AtomicBool::new(false),
            offen: AtomicUsize::new(0),
            angefordert: Mutex::new(None),
        });
        let g = Arc::clone(&geteilt);
        thread::spawn(move || {
            Werk::neu(g, tx).laufe(oeffner, &rx);
            let _ = tx_fertig.send(());
        });
        Self { auftraege, meldungen, fertig, geteilt }
    }

    pub fn sende(&self, a: Auftrag) {
        if matches!(a, Auftrag::Messen(_) | Auftrag::Uebernehmen(_)) {
            *sperre(&self.geteilt.angefordert) = Some(Instant::now());
        }
        self.geteilt.offen.fetch_add(1, Ordering::SeqCst);
        if self.auftraege.send(a).is_err() {
            self.geteilt.offen.fetch_sub(1, Ordering::SeqCst);
        }
    }

    pub fn beschaeftigt(&self) -> bool {
        self.geteilt.offen.load(Ordering::SeqCst) > 0
    }

    pub fn status(&self) -> Status {
        sperre(&self.geteilt.status).clone()
    }

    pub fn naechste_meldung(&self) -> Option<Meldung> {
        self.meldungen.try_recv().ok()
    }

    pub fn aendere_optionen(&self, f: impl FnOnce(&mut Optionen)) {
        f(&mut sperre(&self.geteilt.optionen));
    }

    /// Bricht Suche, Fahrt, Warten auf Stillstand und Joystick ab.
    pub fn stopp(&self) {
        *sperre(&self.geteilt.joystick) = None;
        self.geteilt.stopp.store(true, Ordering::SeqCst);
    }

    /// Drehgeschwindigkeit (Hz, V) [rad/s]; muss laufend erneuert werden.
    pub fn joystick(&self, hz: f64, v: f64) {
        *sperre(&self.geteilt.joystick) = Some((hz, v, Instant::now()));
    }

    pub fn warnung_gelesen(&self) {
        sperre(&self.geteilt.status).warnung = None;
    }
}

impl Drop for Dienst {
    /// Instrument in Ruhe bringen und Port freigeben (wartet höchstens 3 s).
    fn drop(&mut self) {
        self.geteilt.ende.store(true, Ordering::SeqCst);
        let _ = self.fertig.recv_timeout(Duration::from_secs(3));
    }
}

struct Werk {
    g: Arc<Geteilt>,
    tx: Sender<Meldung>,
    leitung: Option<Box<dyn Leitung>>,
    rohlog: Rohlog,
    tr_id: i32,
    echo: bool,
    angewandt: Option<Vorgabe>,
    laser_an: bool,
    verfolgt: bool,
    tracking: bool,
    /// Der letzte Neustart des Trackings ist gescheitert und wird im nächsten Takt wiederholt.
    tracking_neu: bool,
    joystick: Option<(f64, f64)>,
    /// Dauermessung: vom Gerät abgelehnt (bis zum Neuverbinden) bzw. nach Untätigkeit angehalten.
    dauer_gesperrt: bool,
    dauer_pause: bool,
    /// Motorregler ist eingeschaltet (nach einem Verbindungsabbruch zuerst anhalten).
    motor_an: bool,
    stillstand: Stillstand,
    letzte: Option<Live>,
    /// Vollständiger letzter Wert der laufenden Messung ohne LOCK (zum sofortigen Übernehmen beim Messen).
    letzte_messung: Option<(TachymeterMessung, Instant)>,
    /// Zwischengespeicherte Zusatzdaten je RPC (siehe `ZUSATZ_FEST`).
    zusatz: Vec<(i32, TachymeterMessung)>,
    verloren_seit: Option<Instant>,
    letzte_bewegung: (Instant, [f64; 3]),
    naechste: [Instant; PLAETZE],
    abschluss: bool,
    /// MOT_ReadLockStatus (6021) wird beantwortet; sonst wird der Lock-Zustand aus der laufenden Messung abgeleitet.
    status_lesbar: bool,
    /// RPC, den das Gerät mit GRC 27 abgelehnt hat (ATR/LOCK dann bis zum Neuverbinden gesperrt).
    gesperrt_durch: Option<i32>,
    /// LOCK wurde am Instrument eingeschaltet (LOCK-Taste), nicht vom Feldbuch: Das Feldbuch schaltet ihn dann
    /// nie selbst ab (kein AUT_SetLockStatus 0, kein ATR ein, keine eigene Suche bei Zielverlust).
    lock_vom_geraet: bool,
    /// Beim (Neu-)Verbinden war LOCK am Instrument an (die LOCK-Taste trennt beim iCR70 die Funkverbindung).
    lock_beim_verbinden: bool,
}

type Erg<T> = Result<T, Fehler>;

impl Werk {
    fn neu(g: Arc<Geteilt>, tx: Sender<Meldung>) -> Self {
        let jetzt = Instant::now();
        Self {
            g,
            tx,
            leitung: None,
            rohlog: Rohlog::default(),
            tr_id: 0,
            echo: true,
            angewandt: None,
            laser_an: false,
            verfolgt: false,
            tracking: false,
            tracking_neu: false,
            joystick: None,
            motor_an: false,
            dauer_gesperrt: false,
            dauer_pause: false,
            stillstand: Stillstand::default(),
            letzte: None,
            letzte_messung: None,
            zusatz: Vec::new(),
            verloren_seit: None,
            letzte_bewegung: (jetzt, [0.0; 3]),
            naechste: [jetzt; PLAETZE],
            abschluss: false,
            status_lesbar: true,
            gesperrt_durch: None,
            lock_vom_geraet: false,
            lock_beim_verbinden: false,
        }
    }

    fn opt(&self) -> Optionen {
        sperre(&self.g.optionen).clone()
    }

    fn status(&self, f: impl FnOnce(&mut Status)) {
        f(&mut sperre(&self.g.status));
    }

    fn zustand(&self, z: Zustand) {
        self.status(|s| s.zustand = z);
    }

    fn hinweis(&mut self, text: impl Into<String>) {
        let t: String = text.into();
        self.roh('#', &t);
        self.status(|s| s.meldung.clone_from(&t));
        let _ = self.tx.send(Meldung::Zeile(format!("— {t} —")));
    }

    fn roh(&mut self, richtung: char, zeile: &str) {
        let pfad = sperre(&self.g.optionen).rohlog.clone();
        self.rohlog.schreibe(pfad.as_deref(), richtung, zeile);
        if let Some(f) = self.rohlog.fehler.take() {
            self.status(|s| s.warnung = Some(f));
        }
    }

    fn ende(&self) -> bool {
        self.g.ende.load(Ordering::SeqCst)
    }

    fn abbruch(&self) -> bool {
        !self.abschluss && (self.ende() || self.g.stopp.load(Ordering::SeqCst))
    }

    fn pruefe_abbruch(&self) -> Erg<()> {
        if self.abbruch() { Err(Fehler::Abbruch) } else { Ok(()) }
    }

    // ── Befehle ──────────────────────────────────────────────────────────────

    fn zeile_senden(&mut self, nr: i32, p: &str) -> Erg<i32> {
        self.tr_id = self.tr_id % 7 + 1;
        let tr = if self.echo { self.tr_id } else { 0 };
        let z = geocom::anfrage(nr, tr, p);
        self.roh('>', &z);
        self.motor_an |= nr == rpc::MOT_START;
        self.verwirf_zusatz(nr);
        let l = self.leitung.as_mut().ok_or_else(|| Fehler::Leitung("nicht verbunden".into()))?;
        l.senden(&z).map_err(Fehler::Leitung)?;
        Ok(tr)
    }

    fn zeile_empfangen(&mut self, dauer: Duration) -> Erg<Option<String>> {
        let l = self.leitung.as_mut().ok_or_else(|| Fehler::Leitung("nicht verbunden".into()))?;
        let z = l.empfangen(dauer).map_err(Fehler::Leitung)?;
        if let Some(z) = &z {
            self.roh('<', z);
        }
        Ok(z)
    }

    /// Sendet einen Befehl und wartet auf genau seine Antwort. Verspätete Antworten anderer Befehle werden verworfen.
    fn ruf_roh(&mut self, nr: i32, p: &str, dauer: Duration) -> Erg<(Antwort, String)> {
        let tr = self.zeile_senden(nr, p)?;
        let mut bis = Instant::now() + dauer;
        let mut gestoppt = false;
        loop {
            if !gestoppt && rpc::ist_lang(nr) && self.abbruch() {
                self.zeile_senden(rpc::MOT_STOP, rpc::MOT_NORMAL)?;
                gestoppt = true;
                bis = Instant::now() + ZEIT_STOPP;
            }
            if let Some(z) = self.zeile_empfangen(Duration::from_millis(20))?
                && let Some(a) = geocom::zerlege_antwort(&z)
                && (!self.echo || a.tr_id == tr)
            {
                if !gestoppt {
                    self.motor_an &= !(nr == rpc::MOT_STOP && a.rc == 0);
                    return Ok((a, z));
                }
                // Antwort des Stopp-Befehls abholen, damit sie nicht dem nächsten Befehl zugeordnet wird
                let frist = Instant::now() + Duration::from_secs(1);
                while Instant::now() < frist {
                    if self.zeile_empfangen(Duration::from_millis(50))?.is_some() {
                        return Err(Fehler::Abbruch);
                    }
                }
                return Err(if self.echo { Fehler::Abbruch } else { Fehler::Leitung("Antwort auf Stopp fehlt".into()) });
            }
            if Instant::now() >= bis {
                // Ohne Transaktionsnummer (oder nach Stopp) wäre die nächste Antwort nicht mehr sicher zuzuordnen
                return Err(if !self.echo || gestoppt { Fehler::Leitung(format!("keine Antwort auf RPC {nr}")) } else { Fehler::Zeit(nr) });
            }
        }
    }

    fn ruf_mit(&mut self, nr: i32, p: &str, dauer: Duration) -> Erg<Antwort> {
        let (a, _) = self.ruf_roh(nr, p, dauer)?;
        // 3079–3081 sind am iCR70 Kommunikationsfehler (z. B. unbekannter Befehl)
        if a.rc == 0 || (geocom::ist_informativ(a.rc) && !(3079..=3081).contains(&a.rc)) { Ok(a) } else { Err(Fehler::Rc(a.rc)) }
    }

    fn ruf(&mut self, nr: i32, p: &str) -> Erg<Antwort> {
        self.ruf_mit(nr, p, if rpc::ist_lang(nr) { ZEIT_LANG } else { ZEIT_KURZ })
    }

    /// Freiwilliger Befehl: Ablehnung oder Schweigen des Geräts wird hingenommen, ein Verbindungsabbruch nicht.
    fn versuch(&mut self, nr: i32, p: &str) -> Erg<Option<Antwort>> {
        match self.ruf(nr, p) {
            Ok(a) => Ok(Some(a)),
            Err(Fehler::Rc(_) | Fehler::Zeit(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn lies(&mut self, nr: i32, p: &str, dauer: Duration) -> Erg<TachymeterMessung> {
        let (a, z) = self.ruf_roh(nr, p, dauer)?;
        let m = geocom::parse_antwort(&z, nr).ok_or(Fehler::Rc(a.rc))?;
        if m.typ == MessungsTyp::Fehler { Err(Fehler::Rc(a.rc)) } else { Ok(m) }
    }

    /// Lock-Zustand (0 aus, 1 eingerastet, 2 Vorhersage). Beantwortet das Gerät 6021 nicht, gilt das Ziel als
    /// eingerastet, solange die laufende Messung eine gültige Strecke liefert.
    /// Lehnt das Gerät 6021 mit GRC 27 ab (z. B. während LOCK über die Taste am Instrument), wird nur informiert
    /// und ab dann ebenso aus der laufenden Messung abgeleitet: Messen und „Fast“ bleiben möglich.
    fn lockstatus(&mut self) -> Erg<i32> {
        if self.status_lesbar {
            match self.ruf(rpc::GET_LOCK_STATUS, "") {
                Ok(a) => return Ok(a.daten.first().and_then(|t| t.trim().parse().ok()).unwrap_or(0)),
                Err(Fehler::Rc(rpc::RC_NICHT_VERFUEGBAR)) => {
                    self.status_lesbar = false;
                    self.hinweis(
                        "Info: Das Gerät meldet den LOCK-Status mit GRC 27 nicht – gemessen wird trotzdem, der Lock-Zustand wird aus der laufenden Messung abgeleitet.",
                    );
                }
                Err(e) => return Err(e),
            }
        }
        if !self.tracking {
            return Ok(rpc::LOCKED_IN);
        }
        match self.lies(geocom::RPC_TMC_GET_SIMPLE_MEA, "300,1", ZEIT_KURZ) {
            Ok(m) if gueltige_strecke(&m).is_some() => Ok(rpc::LOCKED_IN),
            Ok(_) | Err(Fehler::Rc(_)) => Ok(rpc::PREDICTION),
            Err(e) => Err(e),
        }
    }

    /// Steuerbefehl für ATR/LOCK: GRC 27 sperrt ATR/LOCK bis zum Neuverbinden und wird klar gemeldet.
    fn ruf_lock(&mut self, nr: i32, p: &str) -> Erg<Antwort> {
        match self.ruf(nr, p) {
            Err(Fehler::Rc(rpc::RC_NICHT_VERFUEGBAR)) => {
                self.gesperrt_durch = Some(nr);
                self.status(|s| {
                    s.hat_lock = false;
                    s.lock_gesperrt = true;
                });
                Err(Fehler::Gesperrt(nr))
            }
            e => e,
        }
    }

    // ── Hauptschleife ────────────────────────────────────────────────────────

    fn laufe(&mut self, mut oeffner: Oeffner, rx: &Receiver<Auftrag>) {
        let mut schon_verbunden = false;
        while !self.ende() {
            self.zustand(Zustand::Verbindet);
            let offen = oeffner().map_err(Fehler::Leitung).and_then(|l| {
                self.leitung = Some(l);
                self.initialisiere()
            });
            match offen {
                Ok(name) => {
                    schon_verbunden = true;
                    self.melde_verbunden(&name);
                    let mut ergebnis = self.nach_verbinden();
                    let f = loop {
                        let nr = match ergebnis {
                            Err(Fehler::Leitung(f)) => break f,
                            Err(Fehler::Zeit(nr)) => nr,
                            _ => match self.arbeite(rx) {
                                Fehler::Zeit(nr) => nr,
                                Fehler::Leitung(f) => break f,
                                e => break e.text(),
                            },
                        };
                        if self.ende() {
                            break String::new();
                        }
                        // Schweigen ist am iCR70 kein Abbruch: Nach der LOCK-Taste antwortet es eine Weile nicht. Wie im
                        // ICR70-Test bleibt die Leitung offen – Schließen und Neuverbinden beendet dort den LOCK.
                        ergebnis = self.warte_auf_geraet(rx, nr).and_then(|()| {
                            self.melde_verbunden(&name);
                            self.nach_verbinden()
                        });
                    };
                    if self.ende() {
                        break;
                    }
                    self.hinweis(format!("Verbindung unterbrochen: {f} – wird neu aufgebaut"));
                    let _ = self.tx.send(Meldung::Getrennt);
                }
                Err(e) if !schon_verbunden => {
                    let t = match &e {
                        Fehler::Leitung(t) => t.clone(),
                        _ => format!("{}. Ist iCON build beendet und der GeoCOM-Modus am Instrument aktiv?", e.text()),
                    };
                    self.leitung = None;
                    self.zustand(Zustand::Getrennt);
                    let _ = self.tx.send(Meldung::VerbindenFehler(t));
                    return;
                }
                Err(_) => {}
            }
            self.leitung = None;
            self.tracking = false;
            self.letzte_messung = None;
            self.tracking_neu = false;
            self.joystick = None;
            self.angewandt = None;
            self.g.stopp.store(false, Ordering::SeqCst);
            self.status(|s| {
                s.verbunden = false;
                s.neu_verbinden = true;
                s.live = None;
                s.winkel = None;
                s.neigung = None;
                s.akku = None;
            });
            // Wartende Aufträge gelten nicht mehr
            while let Ok(a) = rx.try_recv() {
                self.melde_fehler(&a, &Fehler::Leitung("Verbindung unterbrochen".into()));
                self.g.offen.fetch_sub(1, Ordering::SeqCst);
            }
            let bis = Instant::now() + WARTEN_NEU_VERBINDEN;
            while Instant::now() < bis && !self.ende() {
                thread::sleep(Duration::from_millis(50));
            }
        }
        self.hinterlasse_ruhe();
        self.leitung = None;
    }

    fn melde_verbunden(&mut self, name: &str) {
        self.status(|s| {
            s.verbunden = true;
            s.neu_verbinden = false;
            s.zustand = Zustand::Ruhe;
            s.geraet = name.to_string();
        });
        let _ = self.tx.send(Meldung::Verbunden(name.to_string()));
    }

    /// Nach dem (Wieder-)Verbinden: LOCK am Instrument übernehmen, eigene Verfolgung fortsetzen oder Ruhe.
    fn nach_verbinden(&mut self) -> Erg<()> {
        let o = self.opt();
        // LOCK am Instrument: wie im ICR70-Test nur das Trackingprogramm starten – kein Stopp der Messung,
        // kein EDM-, Zieltyp- oder Prismenwechsel
        // Unabhängig vom eingestellten Messmodus: Mit LOCK zielt das Instrument auf ein Prisma
        if self.lock_beim_verbinden && (self.lock_vom_geraet || o.weiterverfolgen) {
            self.uebernimm_lock("LOCK am Instrument aktiv – Zielverfolgung übernommen, Einstellungen bleiben unverändert")
        } else if self.verfolgt && o.weiterverfolgen {
            self.nimm_wieder_auf()
        } else {
            self.lock_aus()
        }
    }

    /// Merkt sich, ob LOCK am Instrument an ist. Ein vom Feldbuch gesetzter LOCK bleibt seiner, jeder andere gehört
    /// dem Instrument; ist der LOCK des Instruments aus, endet auch die Verfolgung im Feldbuch.
    fn merke_lock_am_geraet(&mut self, lock_an: bool) {
        if !lock_an {
            if self.lock_vom_geraet && self.verfolgt {
                self.verfolgt = false;
                self.status(|s| s.verfolgt = false);
            }
            self.lock_vom_geraet = false;
        } else if !self.verfolgt {
            self.lock_vom_geraet = true;
        }
        self.lock_beim_verbinden = lock_an;
    }

    /// Das Gerät schweigt: Leitung offen lassen und bis `WARTEN_GERAET` per NullProc warten. Bleibt es stumm, gilt
    /// die Verbindung als unterbrochen (`Fehler::Leitung`).
    fn warte_auf_geraet(&mut self, rx: &Receiver<Auftrag>, nr: i32) -> Erg<()> {
        self.hinweis(format!(
            "Gerät antwortet nicht (RPC {nr}) – Verbindung bleibt offen, warte bis zu {} s (z. B. nach der LOCK-Taste)",
            WARTEN_GERAET.as_secs()
        ));
        let _ = self.tx.send(Meldung::Getrennt);
        self.letzte_messung = None;
        self.joystick = None;
        self.g.stopp.store(false, Ordering::SeqCst);
        self.status(|s| {
            s.verbunden = false;
            s.neu_verbinden = true;
            s.zustand = Zustand::Verbindet;
            s.live = None;
            s.winkel = None;
        });
        let bis = Instant::now() + WARTEN_GERAET;
        loop {
            while let Ok(a) = rx.try_recv() {
                self.melde_fehler(&a, &Fehler::Text("Gerät antwortet nicht – bitte warten.".into()));
                self.g.offen.fetch_sub(1, Ordering::SeqCst);
            }
            if self.ende() {
                return Err(Fehler::Leitung(String::new()));
            }
            match self.ruf_mit(rpc::NULL_PROC, "", Duration::from_millis(1500)) {
                Ok(_) | Err(Fehler::Rc(_)) => break,
                Err(Fehler::Zeit(_)) if Instant::now() < bis => {}
                Err(Fehler::Zeit(_)) => return Err(Fehler::Leitung(format!("keine Antwort auf RPC {nr}"))),
                Err(e) => return Err(e),
            }
        }
        let an = self.lock_am_geraet()? == Some(true);
        self.merke_lock_am_geraet(an);
        self.naechste = [Instant::now(); PLAETZE];
        self.hinweis(if an { "Gerät antwortet wieder – LOCK am Instrument ist an" } else { "Gerät antwortet wieder" });
        Ok(())
    }

    /// Beim Trennen: Motor, Tracking, LOCK und Laserpointer aus.
    fn hinterlasse_ruhe(&mut self) {
        self.abschluss = true;
        let kurz = Duration::from_millis(500);
        if self.joystick.is_some() || self.motor_an {
            let _ = self.ruf_mit(rpc::MOT_STOP, rpc::MOT_NORMAL, kurz);
        }
        // Einen LOCK am Instrument nicht durch Anhalten der Messung stören
        if self.tracking && !self.lock_vom_geraet {
            let _ = self.ruf_mit(geocom::RPC_TMC_DO_MEASURE, "3,1", kurz);
        }
        // Ein über die LOCK-Taste eingeschalteter LOCK bleibt dem Instrument überlassen
        if self.verfolgt && !self.lock_vom_geraet {
            let _ = self.ruf_mit(rpc::SET_LOCK, "0", kurz);
        }
        if self.laser_an {
            let _ = self.ruf_mit(geocom::RPC_EDM_LASERPOINTER, "0", kurz);
        }
    }

    /// Prüft die Verbindung, liest Gerätedaten und Fähigkeiten.
    fn initialisiere(&mut self) -> Erg<String> {
        self.echo = true;
        if let Err(e) = self.ruf_mit(rpc::NULL_PROC, "", Duration::from_secs(2)) {
            // Manche Geräte melden die Transaktionsnummer nicht zurück
            if !matches!(e, Fehler::Zeit(_)) {
                return Err(e);
            }
            self.echo = false;
            self.ruf_mit(rpc::NULL_PROC, "", Duration::from_secs(2)).map_err(|_| Fehler::Text("Das Gerät antwortet nicht auf GeoCOM".into()))?;
        }
        let text = |a: Option<Antwort>, trenner: &str| a.map(|a| a.daten.join(trenner).replace('"', "")).unwrap_or_default();
        let name = text(self.versuch(rpc::INSTRUMENT_NAME, "")?, " ");
        let nummer = text(self.versuch(rpc::INSTRUMENT_NO, "")?, " ");
        let fw = text(self.versuch(rpc::SW_VERSION, "")?, ".");
        // Fähigkeiten nicht nach Modell, sondern nach Antwort des Geräts
        // Nach einem Verbindungsabbruch während Joystick oder Fahrt dreht sich das Instrument womöglich noch
        if self.motor_an {
            self.versuch(rpc::MOT_STOP, rpc::MOT_NORMAL)?;
        }
        // Lesebefehle entscheiden nicht über ATR/LOCK: Manche Firmware lehnt 18008/6021 mit GRC 27 ab, obwohl
        // die Steuerbefehle funktionieren. Gesperrt wird erst, wenn ein Steuerbefehl selbst ablehnt (`ruf_lock`).
        let mut fehlend = Vec::new();
        let mut lock_an = false;
        self.status_lesbar = true;
        for nr in [rpc::GET_LOCK, rpc::GET_LOCK_STATUS] {
            let grund = match self.ruf(nr, "") {
                Ok(a) => {
                    lock_an |= nr == rpc::GET_LOCK && a.daten.first().is_some_and(|t| t.trim() == "1");
                    continue;
                }
                Err(Fehler::Rc(rc)) => format!("GRC {rc}"),
                Err(Fehler::Zeit(_)) => "keine Antwort".to_string(),
                Err(e) => return Err(e),
            };
            fehlend.push(format!("RPC {nr} ({grund})"));
            self.status_lesbar &= nr != rpc::GET_LOCK_STATUS;
        }
        self.gesperrt_durch = None;
        self.merke_lock_am_geraet(lock_an);
        self.status(|s| {
            s.hat_lock = true;
            s.lock_gesperrt = false;
        });
        // Eine vom letzten Lauf (Absturz, iCON) liegen gebliebene Messung beenden; die laufende
        // Streckenmessung beginnt erst mit dem ersten „Messen“, nicht schon nach dem Verbinden
        // Bei LOCK am Instrument bleibt dessen Messung unberührt
        if !lock_an {
            self.versuch(geocom::RPC_TMC_DO_MEASURE, "3,1")?;
        }
        self.dauer_gesperrt = false;
        self.dauer_pause = true;
        if !fehlend.is_empty() {
            self.hinweis(format!(
                "Gerät beantwortet {} nicht – ATR/LOCK wird trotzdem versucht{}",
                fehlend.join(", "),
                if self.status_lesbar { "" } else { "; der Lock-Zustand wird aus der laufenden Messung abgeleitet" }
            ));
        }
        self.naechste = [Instant::now(); PLAETZE];
        self.zusatz.clear();
        Ok(format!("{name}, Seriennummer {nummer}, Firmware {fw}"))
    }

    /// Bearbeitet Aufträge, bis die Leitung abbricht (`Fehler::Leitung`, leer beim Beenden) oder das Gerät
    /// schweigt (`Fehler::Zeit`).
    fn arbeite(&mut self, rx: &Receiver<Auftrag>) -> Fehler {
        loop {
            if self.ende() {
                return Fehler::Leitung(String::new());
            }
            let schritt = match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(a) => {
                    // Ein „Stopp“ vor diesem Auftrag gilt nicht ihm, sondern dem Vorgänger
                    let e = self.fuehre_aus(&a);
                    self.g.offen.fetch_sub(1, Ordering::SeqCst);
                    match e {
                        // Ablehnung oder Schweigen bei einem Auftrag ist gemeldet; der Herzschlag prüft die Verbindung
                        Err(Fehler::Leitung(t)) => Err(Fehler::Leitung(t)),
                        _ => Ok(()),
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return Fehler::Leitung(String::new()),
                Err(RecvTimeoutError::Timeout) => self.takt(),
            };
            match schritt {
                Ok(()) => {}
                Err(Fehler::Leitung(t)) => return Fehler::Leitung(t),
                Err(Fehler::Zeit(nr)) => return Fehler::Zeit(nr),
                Err(Fehler::Abbruch) => {
                    if !self.ende()
                        && let Err(Fehler::Leitung(t)) = self.nach_stopp()
                    {
                        return Fehler::Leitung(t);
                    }
                }
                Err(e) => self.hinweis(e.text()),
            }
        }
    }

    /// Aufräumen nach „Stopp“: Motor anhalten, Verfolgung aus.
    fn nach_stopp(&mut self) -> Erg<()> {
        self.g.stopp.store(false, Ordering::SeqCst);
        self.versuch(rpc::MOT_STOP, rpc::MOT_NORMAL)?;
        self.joystick = None;
        self.lock_aus()?;
        self.hinweis("Angehalten");
        Ok(())
    }

    fn faellig(&mut self, i: usize, takt: Duration) -> bool {
        let jetzt = Instant::now();
        if jetzt < self.naechste[i] {
            return false;
        }
        self.naechste[i] = jetzt + takt;
        true
    }

    fn takt(&mut self) -> Erg<()> {
        self.pruefe_abbruch()?;
        self.treibe_joystick()?;
        if self.joystick.is_some() {
            return Ok(());
        }
        self.pruefe_lock_taste()?;
        if self.verfolgt {
            if self.faellig(T_VERFOLGEN, TAKT) {
                self.verfolge()?;
            }
        } else if self.dauer_gewuenscht() && !self.dauer_pause {
            self.treibe_dauermessung()?;
        } else {
            if self.opt().winkel_lesen && self.faellig(T_WINKEL, TAKT_WINKEL) {
                match self.lies(geocom::RPC_TMC_GET_ANGLE, "0", ZEIT_KURZ) {
                    Ok(m) => self.status(|s| s.winkel = m.hz_gon.zip(m.v_gon)),
                    Err(Fehler::Rc(_)) => self.status(|s| s.winkel = None),
                    Err(e) => return Err(e),
                }
            }
            if self.faellig(T_HERZSCHLAG, TAKT_HERZSCHLAG) {
                self.ruf(rpc::NULL_PROC, "")?;
            }
        }
        if self.opt().neigung_lesen && self.faellig(T_NEIGUNG, TAKT_WINKEL) {
            match self.lies(geocom::RPC_TMC_GET_ANGLE1, "1", ZEIT_KURZ) {
                Ok(m) => self.status(|s| s.neigung = m.kreuz_neigung_rad.zip(m.laengs_neigung_rad).map(|n| (n, Instant::now()))),
                Err(Fehler::Rc(_)) => self.status(|s| s.neigung = None),
                Err(e) => return Err(e),
            }
        }
        if self.faellig(T_ZUSATZ, TAKT_ZUSATZ) {
            self.lies_zusatz()?;
        }
        if self.faellig(T_AKKU, TAKT_AKKU) {
            let a = self.versuch(rpc::CHECK_POWER, "")?.and_then(|a| a.daten.first()?.parse().ok());
            self.status(|s| s.akku = a);
        }
        Ok(())
    }

    // ── Dauermessung ohne LOCK (wie iCON build) ──────────────────────────────

    fn dauer_gewuenscht(&self) -> bool {
        let o = sperre(&self.g.optionen);
        o.dauermessung && o.vorgabe.modus == MessModus::Prisma && !self.dauer_gesperrt
    }

    /// Hält die laufende Streckenmessung in Gang und liest den aktuellen Wert; nach Untätigkeit wird sie angehalten.
    fn treibe_dauermessung(&mut self) -> Erg<()> {
        if !self.tracking {
            self.richte_ein()?;
            match self.starte_tracking() {
                Ok(()) => self.letzte_bewegung.0 = Instant::now(),
                Err(Fehler::Rc(rc)) => {
                    self.dauer_gesperrt = true;
                    let _ = self.stoppe_tracking();
                    self.hinweis(format!("Laufende Streckenmessung nicht möglich ({}) – es wird einzeln gemessen", rpc::fehler_text(rc)));
                    return Ok(());
                }
                Err(e) => return Err(e),
            }
        }
        if self.faellig(T_VERFOLGEN, TAKT) {
            self.lies_live()?;
        }
        let pause = self.opt().pause_nach;
        if !pause.is_zero() && self.letzte_bewegung.0.elapsed() >= pause {
            self.stoppe_tracking()?;
            self.dauer_pause = true;
            self.status(|s| s.live = None);
            self.hinweis("Laufende Streckenmessung nach Untätigkeit angehalten – „Messen“ startet sie wieder");
        }
        Ok(())
    }

    /// Übernimmt den aktuellen Wert der laufenden Messung (je Messung ein frischer Wert, ggf. gemittelt).
    fn messe_laufend(&mut self, o: &Optionen, zielhoehe: f64) -> Erg<TachymeterMessung> {
        if !self.tracking {
            self.starte_tracking()?;
        }
        let mut werte = Vec::new();
        // Ein frischer Wert aus der laufenden Abfrage wird ohne neuen Befehl übernommen
        if let Some((m, zeit)) = self.letzte_messung.take()
            && zeit.elapsed() <= LIVE_HOECHSTALTER
        {
            self.roh('#', &format!("Messung: laufender Wert übernommen ({} ms alt)", zeit.elapsed().as_millis()));
            werte.push(m);
        }
        let bis = Instant::now() + ZEIT_MESSEN;
        while werte.len() < o.anzahl.clamp(1, 20) {
            if !werte.is_empty() {
                thread::sleep(TAKT);
            }
            self.pruefe_abbruch()?;
            let m = match self.lies(geocom::RPC_TMC_GET_SIMPLE_MEA, "300,1", ZEIT_KURZ) {
                Ok(m) => Some(m),
                Err(Fehler::Rc(_)) => None,
                Err(e) => return Err(e),
            };
            match m.filter(|m| gueltige_strecke(m).is_some() && m.hz_gon.is_some() && m.v_gon.is_some()) {
                Some(m) => werte.push(m),
                None if Instant::now() >= bis => return Err(Fehler::Text("Keine Strecke – Prisma anzielen.".into())),
                None => thread::sleep(Duration::from_millis(100)),
            }
        }
        let mut m = mittel(&werte);
        self.ergaenze_zusatzdaten(&mut m)?;
        m.zielhoehe_m = Some(zielhoehe);
        m.lock_status = Some(if self.verfolgt { "LOCKED_IN" } else { "AUS" }.into());
        m.bemerkung = if werte.len() > 1 { format!("Mittel aus {} Werten der laufenden Messung", werte.len()) } else { "aus laufender Messung".into() };
        self.dauer_pause = false;
        self.letzte_bewegung.0 = Instant::now();
        Ok(m)
    }

    // ── Joystick ─────────────────────────────────────────────────────────────

    fn treibe_joystick(&mut self) -> Erg<()> {
        let wunsch = sperre(&self.g.joystick).filter(|w| w.2.elapsed() < JOYSTICK_GUELTIG);
        match (wunsch, self.joystick) {
            (None, None) => {}
            (None, Some(_)) => {
                self.versuch(rpc::MOT_VELOCITY, "0,0")?;
                self.ruf(rpc::MOT_STOP, rpc::MOT_NORMAL)?;
                self.joystick = None;
                self.zustand(Zustand::Ruhe);
            }
            (Some((hz, v, _)), vorher) => {
                if vorher.is_none() {
                    self.lock_aus()?;
                    self.ruf(rpc::MOT_START, rpc::MOT_OCONST)?;
                    self.zustand(Zustand::Joystick);
                    self.joystick = Some((0.0, 0.0));
                }
                let alt = self.joystick.unwrap_or_default();
                if ((hz - alt.0).abs() > 1e-3 || (v - alt.1).abs() > 1e-3) && self.faellig(T_JOYSTICK, TAKT_JOYSTICK) {
                    self.ruf(rpc::MOT_VELOCITY, &format!("{hz:.4},{v:.4}"))?;
                    self.joystick = Some((hz, v));
                }
            }
        }
        Ok(())
    }

    // ── Suchen, Einrasten, Verfolgen ─────────────────────────────────────────

    fn lock_aus(&mut self) -> Erg<()> {
        self.stoppe_tracking()?;
        // AUT_SetLockStatus 0 würde einen über die LOCK-Taste eingeschalteten LOCK abschalten
        if !self.lock_vom_geraet {
            self.versuch(rpc::SET_LOCK, "0")?;
        }
        self.lock_vom_geraet = false;
        self.verfolgt = false;
        self.tracking_neu = false;
        self.verloren_seit = None;
        self.status(|s| {
            s.verfolgt = false;
            s.live = None;
            s.zustand = Zustand::Ruhe;
        });
        Ok(())
    }

    fn prisma_noetig(&self) -> Erg<()> {
        if let Some(nr) = self.gesperrt_durch {
            return Err(Fehler::Gesperrt(nr));
        }
        if self.opt().vorgabe.modus != MessModus::Prisma {
            return Err(Fehler::Text("Zielverfolgung ist nur im Modus Prisma möglich.".into()));
        }
        Ok(())
    }

    /// Schaltet die automatische Zielerfassung (ATR) ein. Ablehnung wird hingenommen: Die folgende
    /// Feinanzielung meldet dann den eigentlichen Fehler (z. B. 8714 „Zielerfassung nicht eingeschaltet“).
    fn atr_ein(&mut self) -> Erg<()> {
        self.versuch(rpc::SET_ATR, "1")?;
        Ok(())
    }

    /// Feinanzielung und LOCK auf das Ziel im Sichtfeld, in der Reihenfolge der Leica-GeoCOM-Referenz:
    /// ATR ein (18005) – Feinanzielung (9037) – LOCK ein (18007) – Einrasten (9013) – Status (6021).
    /// ATR muss vor LOCK eingeschaltet werden, weil das Einschalten von ATR einen aktiven LOCK-Modus wieder auf
    /// ATR zurückstellt; MOT_LockIn setzt eine erfolgreiche Feinanzielung voraus.
    fn raste_ein(&mut self) -> Erg<()> {
        self.atr_ein()?;
        self.ruf_lock(rpc::FINE_ADJUST, FEINSUCHE)?;
        self.ruf_lock(rpc::SET_LOCK, "1")?;
        self.ruf_lock(rpc::LOCK_IN, "")?;
        let bis = Instant::now() + WARTEN_EINRASTEN;
        // Ohne lesbaren Status gilt ein erfolgreiches MOT_LockIn als eingerastet
        while self.status_lesbar && self.lockstatus()? != rpc::LOCKED_IN {
            if Instant::now() >= bis {
                return Err(Fehler::Text("Ziel angezielt, aber nicht eingerastet".into()));
            }
            self.pruefe_abbruch()?;
            thread::sleep(Duration::from_millis(100));
        }
        self.verloren_seit = None;
        self.verfolgt = true;
        self.status(|s| {
            s.verfolgt = true;
            s.zustand = Zustand::Eingerastet;
        });
        self.starte_tracking()
    }

    /// Ist LOCK am Instrument eingeschaltet? AUS_GetUserLockState (18008) beantwortet das iCR70 auch dann, wenn es
    /// MOT_ReadLockStatus (6021) und die Steuerbefehle mit GRC 27 ablehnt. `None`: nicht lesbar.
    fn lock_am_geraet(&mut self) -> Erg<Option<bool>> {
        Ok(self.versuch(rpc::GET_LOCK, "")?.and_then(|a| a.daten.first().map(|t| t.trim() == "1")))
    }

    /// Wurde LOCK am Instrument eingeschaltet (LOCK-Taste, Prismensuche des Geräts), übernimmt das Feldbuch die
    /// Zielverfolgung samt laufender Streckenmessung; wird er dort wieder ausgeschaltet, endet sie auch im Feldbuch.
    fn pruefe_lock_taste(&mut self) -> Erg<()> {
        // Auch im Modus Reflektorlos: Die LOCK-Taste stellt das Instrument selbst auf Prisma um
        if self.verfolgt && !self.lock_vom_geraet {
            return Ok(());
        }
        if !self.faellig(T_TASTE, TAKT_TASTE) {
            return Ok(());
        }
        let an = match self.lock_am_geraet()? {
            Some(an) => an,
            // Ersatz: eingerastet laut 6021
            None if self.status_lesbar => {
                self.versuch(rpc::GET_LOCK_STATUS, "")?.and_then(|a| a.daten.first()?.trim().parse::<i32>().ok()) == Some(rpc::LOCKED_IN)
            }
            None => return Ok(()),
        };
        if self.verfolgt {
            if !an {
                // Am Instrument ausgeschaltet: nur das Feldbuch beendet die Verfolgung, kein Befehl ans Gerät
                self.lock_aus()?;
                self.hinweis("LOCK am Instrument ausgeschaltet");
            }
            return Ok(());
        }
        if !an {
            return Ok(());
        }
        self.lock_vom_geraet = true;
        self.uebernimm_lock("LOCK am Instrument eingeschaltet – Zielverfolgung übernommen")
    }

    /// Übernimmt einen am Instrument aktiven LOCK wie der ICR70-Test: nur Trackingprogramm (2020) und Messstart
    /// (2008 „1“). Ziel, EDM-Programm, Prisma und Laser bleiben unverändert, sonst endet der LOCK am Gerät.
    fn uebernimm_lock(&mut self, text: &str) -> Erg<()> {
        // Das Instrument hat Ziel und EDM-Programm selbst umgestellt: nach dem LOCK die Vorgabe wieder anwenden
        self.angewandt = None;
        self.letzte = None;
        self.verloren_seit = None;
        self.verfolgt = true;
        self.status(|s| {
            s.verfolgt = true;
            s.zustand = Zustand::Eingerastet;
        });
        self.hinweis(text);
        if self.tracking { Ok(()) } else { self.starte_tracking() }
    }

    /// Vor Messen/Fast: Ist LOCK am Instrument an, das Feldbuch hat es aber noch nicht bemerkt, wird er übernommen.
    fn bemerke_lock_am_geraet(&mut self) -> Erg<()> {
        if self.verfolgt || self.lock_am_geraet()? != Some(true) {
            return Ok(());
        }
        self.lock_vom_geraet = true;
        self.uebernimm_lock("Info: LOCK ist am Instrument eingeschaltet – gemessen wird aus der laufenden Verfolgung")
    }

    /// Sucht (Sichtfeld, Fenster, ggf. rundum) und rastet ein. Schlägt alles fehl, ist LOCK danach aus.
    fn suche(&mut self, rundum: bool) -> Erg<()> {
        self.prisma_noetig()?;
        self.richte_ein()?;
        self.stoppe_tracking()?;
        self.zustand(Zustand::Sucht);
        let mut letzter = match self.raste_ein() {
            Ok(()) => return Ok(()),
            Err(e) if ist_hart(&e) => return Err(e),
            Err(e) => e,
        };
        for stufe in 0..=usize::from(rundum) {
            self.pruefe_abbruch()?;
            self.stoppe_tracking()?;
            self.zustand(Zustand::Sucht);
            self.hinweis(if stufe == 0 { "Suche im Fenster" } else { "Rundumsuche (SpeedSearch)" });
            let gefunden = if stufe == 0 {
                self.ruf_lock(rpc::SEARCH, FENSTER)
            } else {
                self.versuch(rpc::PS_ENABLE_RANGE, "0")?;
                self.ruf_lock(rpc::PS_SEARCH_NEXT, "1,0")
            };
            match gefunden.and_then(|_| self.raste_ein()) {
                Ok(()) => return Ok(()),
                Err(e) if ist_hart(&e) => return Err(e),
                Err(e) => letzter = e,
            }
        }
        self.lock_aus()?;
        Err(letzter)
    }

    fn starte_tracking(&mut self) -> Erg<()> {
        if self.versuch(geocom::RPC_TMC_SET_EDM_MODE, &EDM_LAUFEND.to_string())?.is_none() {
            self.ruf(geocom::RPC_TMC_SET_EDM_MODE, &EDM_LAUFEND_ERSATZ.to_string())?;
        }
        self.tracking = true;
        self.letzte_messung = None;
        self.ruf_mit(geocom::RPC_TMC_DO_MEASURE, "1,1", ZEIT_MESSEN)?;
        self.tracking_neu = false;
        self.stillstand.leeren();
        self.letzte_bewegung.0 = Instant::now();
        Ok(())
    }

    fn stoppe_tracking(&mut self) -> Erg<()> {
        if !self.tracking {
            return Ok(());
        }
        self.letzte_messung = None;
        self.versuch(geocom::RPC_TMC_DO_MEASURE, "3,1")?;
        let edm = self.opt().vorgabe.modus.edm_programm();
        // Schlägt das Zurückstellen fehl, darf nicht mit dem Trackingprogramm gemessen werden
        self.ruf(geocom::RPC_TMC_SET_EDM_MODE, &edm.to_string())?;
        self.tracking = false;
        Ok(())
    }

    /// Ein Takt der Verfolgung: LOCK-Zustand, laufende Messung, Zielverlust.
    fn verfolge(&mut self) -> Erg<()> {
        let st = self.lockstatus()?;
        if st == rpc::LOCKED_IN {
            if let Some(seit) = self.verloren_seit.take() {
                self.hinweis(format!("Ziel nach {:.1} s wieder erfasst", seit.elapsed().as_secs_f64()));
                self.letzte_bewegung.0 = Instant::now();
            }
            if self.tracking_neu {
                self.starte_tracking()?;
            }
            self.zustand(if self.tracking { Zustand::Eingerastet } else { Zustand::Pause });
            if self.tracking {
                self.lies_live()?;
                let pause = self.opt().pause_nach;
                // Anhalten (2008 „3“, EDM-Programm zurück) kann einen LOCK am Instrument beenden
                if !pause.is_zero() && !self.lock_vom_geraet && self.letzte_bewegung.0.elapsed() >= pause {
                    self.stoppe_tracking()?;
                    self.status(|s| s.live = None);
                    self.hinweis("Tracking nach Untätigkeit angehalten, LOCK bleibt an");
                }
            }
            return Ok(());
        }
        let neu = self.verloren_seit.is_none();
        let seit = *self.verloren_seit.get_or_insert_with(Instant::now);
        self.status(|s| {
            s.live = None;
            s.zustand = Zustand::Vorhersage;
        });
        self.stillstand.leeren();
        if neu {
            self.hinweis(if st == rpc::PREDICTION { "Ziel verdeckt – warte" } else { "Ziel verloren – warte" });
        }
        // Ein über die LOCK-Taste eingeschalteter LOCK sucht selbst wieder; das Feldbuch greift nicht ein
        if self.lock_vom_geraet {
            return Ok(());
        }
        if seit.elapsed() >= WARTEN_WIEDER { self.suche_neu() } else { Ok(()) }
    }

    /// Nach Zielverlust: zur letzten Richtung drehen, Fenster, dann rundum suchen.
    fn suche_neu(&mut self) -> Erg<()> {
        self.stoppe_tracking()?;
        self.zustand(Zustand::Sucht);
        if let Some(l) = self.letzte.clone() {
            self.versuch(rpc::SET_LOCK, "0")?;
            match self.fahre(l.hz, l.v) {
                Err(e) if ist_hart(&e) => return Err(e),
                _ => {}
            }
        }
        match self.suche(true) {
            Ok(()) => {
                self.hinweis("Ziel wieder eingerastet");
                Ok(())
            }
            Err(e) if ist_hart(&e) => Err(e),
            Err(e) => {
                self.lock_aus()?;
                self.hinweis(format!("Ziel verloren: {}", e.text()));
                let _ = self.tx.send(Meldung::ZielVerloren);
                Ok(())
            }
        }
    }

    fn nimm_wieder_auf(&mut self) -> Erg<()> {
        // Während des Abbruchs kann das Trackingprogramm noch laufen
        self.tracking = true;
        self.stoppe_tracking()?;
        self.richte_ein()?;
        // Das Gerät verfolgt während eines Funkabbruchs meist weiter
        if self.lockstatus()? == rpc::LOCKED_IN {
            self.hinweis("Zielverfolgung läuft weiter");
            return self.starte_tracking();
        }
        self.suche_neu()
    }

    fn lies_live(&mut self) -> Erg<()> {
        let m = match self.lies(geocom::RPC_TMC_GET_SIMPLE_MEA, "200,1", ZEIT_KURZ) {
            Ok(m) => m,
            Err(Fehler::Rc(_)) => {
                self.status(|s| s.live = None);
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        self.status(|s| s.winkel = m.hz_gon.zip(m.v_gon));
        let (Some(hz), Some(v), Some(s)) = (m.hz_gon, m.v_gon, gueltige_strecke(&m)) else {
            self.status(|s| s.live = None);
            return Ok(());
        };
        let jetzt = Instant::now();
        let p = lokal(hz, v, s);
        if let Some(l) = &self.letzte {
            let grenze = SPRUNG_GRUND_M + SPRUNG_TEMPO * l.zeit.elapsed().as_secs_f64();
            let d = abstand(lokal(l.hz, l.v, l.s), p);
            if d > grenze && self.opt().sprungwarnung && self.verfolgt {
                let t = format!("Ziel um {d:.1} m gesprungen – ist es das richtige Prisma?");
                self.hinweis(t.clone());
                self.status(|s| s.warnung = Some(t));
            }
        }
        self.stillstand.fuege_hinzu(jetzt, p);
        if abstand(self.letzte_bewegung.1, p) > BEWEGUNG_M {
            self.letzte_bewegung = (jetzt, p);
        }
        let live = Live { hz, v, s, zeit: jetzt };
        self.letzte_messung = Some((m, jetzt));
        self.letzte = Some(live.clone());
        self.status(|s| s.live = Some(live));
        Ok(())
    }

    // ── Aufträge ─────────────────────────────────────────────────────────────

    fn melde_fehler(&mut self, a: &Auftrag, e: &Fehler) {
        let t = e.text();
        let m = match a {
            Auftrag::Messen(_) | Auftrag::Uebernehmen(_) => Meldung::Messung(Box::new(Err(t))),
            Auftrag::Anfahren { .. } => Meldung::Anfahren(Err(t)),
            Auftrag::Modus(_) => Meldung::Modus(Err(t)),
            Auftrag::Laser(_) => Meldung::Laser(Err(t)),
            _ => {
                self.hinweis(t);
                return;
            }
        };
        let _ = self.tx.send(m);
    }

    fn fuehre_aus(&mut self, a: &Auftrag) -> Erg<()> {
        // Ein noch laufender Joystick wird zuerst angehalten
        *sperre(&self.g.joystick) = None;
        self.letzte_bewegung.0 = Instant::now();
        let e = self.treibe_joystick().and_then(|()| self.bearbeite(a));
        self.zustand(match (self.verfolgt, self.tracking) {
            (false, _) => Zustand::Ruhe,
            (true, true) => Zustand::Eingerastet,
            (true, false) => Zustand::Pause,
        });
        let Err(f) = e else {
            return Ok(());
        };
        self.melde_fehler(a, &f);
        if matches!(f, Fehler::Abbruch) && !self.ende() {
            // Beim Messen (Warten auf Stillstand) bleibt LOCK an, bei Suche und Fahrt wird angehalten
            if matches!(a, Auftrag::Messen(_) | Auftrag::Uebernehmen(_)) {
                self.g.stopp.store(false, Ordering::SeqCst);
                return Ok(());
            }
            return self.nach_stopp();
        }
        Err(f)
    }

    fn bearbeite(&mut self, a: &Auftrag) -> Erg<()> {
        match a {
            Auftrag::Messen(zh) => {
                let wartezeit = sperre(&self.g.angefordert).take().map_or(0, |t| t.elapsed().as_millis());
                self.roh('#', &format!("Messen angefordert (wartete {wartezeit} ms)"));
                let m = self.messe(*zh)?;
                let _ = self.tx.send(Meldung::Messung(Box::new(Ok(m))));
                self.roh('#', "Messung übergeben");
                self.nach_messung(true);
            }
            Auftrag::Uebernehmen(zh) => {
                let wartezeit = sperre(&self.g.angefordert).take().map_or(0, |t| t.elapsed().as_millis());
                self.roh('#', &format!("Speichern angefordert (wartete {wartezeit} ms)"));
                match self.uebernimm(*zh) {
                    Ok(m) => {
                        let _ = self.tx.send(Meldung::Messung(Box::new(Ok(m))));
                        self.roh('#', "Messung übergeben");
                        self.nach_messung(true);
                    }
                    Err(e) => {
                        if !matches!(e, Fehler::Leitung(_)) {
                            self.nach_messung(false);
                        }
                        return Err(e);
                    }
                }
            }
            Auftrag::Anfahren { hz, v, suchen } => {
                let t = self.fahre_an(*hz, *v, *suchen)?;
                let _ = self.tx.send(Meldung::Anfahren(Ok(t)));
            }
            Auftrag::Modus(m) => {
                if *m == MessModus::Prisma { self.stoppe_tracking()? } else { self.lock_aus()? }
                self.angewandt = None;
                self.setze_modus(*m)?;
                sperre(&self.g.optionen).vorgabe.modus = *m;
                let _ = self.tx.send(Meldung::Modus(Ok(*m)));
                if self.verfolgt {
                    self.starte_tracking()?;
                }
            }
            Auftrag::Laser(an) => {
                self.ruf(geocom::RPC_EDM_LASERPOINTER, &i32::from(*an).to_string())?;
                self.laser_an = *an;
                if let Some(v) = self.angewandt.as_mut() {
                    v.laser_an = *an;
                }
                sperre(&self.g.optionen).vorgabe.laser_an = *an;
                let _ = self.tx.send(Meldung::Laser(Ok(*an)));
            }
            Auftrag::AtrZielen => {
                // ATR einschalten würde einen am Instrument eingeschalteten LOCK abschalten
                if self.verfolgt || self.lock_am_geraet()? == Some(true) {
                    self.hinweis("Info: LOCK ist am Instrument eingeschaltet – ATR-Anzielen entfällt");
                    return Ok(());
                }
                self.prisma_noetig()?;
                self.richte_ein()?;
                self.zustand(Zustand::Sucht);
                self.atr_ein()?;
                self.ruf_lock(rpc::FINE_ADJUST, FEINSUCHE)?;
                self.hinweis("Prisma angezielt (ATR)");
            }
            Auftrag::Einrasten { rundum } => {
                // Bewusste Neuerfassung: kein Vergleich mit dem früheren Ziel
                self.letzte = None;
                self.suche(*rundum)?;
                self.hinweis("Prisma eingerastet");
            }
            Auftrag::LockAus => {
                // Ausdrücklicher Wunsch: auch einen über die Taste eingeschalteten LOCK abschalten
                self.lock_vom_geraet = false;
                self.lock_aus()?;
            }
            Auftrag::Fortsetzen => {
                if self.verfolgt && !self.tracking {
                    self.starte_tracking()?;
                }
            }
            Auftrag::Roh(z) => {
                let nr = geocom::rpc_aus_anfrage(z);
                let p = z.split_once(':').filter(|_| z.starts_with("%R1Q,")).map(|x| x.1.to_string());
                let p = p.ok_or_else(|| Fehler::Text("Nur GeoCOM-Befehle (%R1Q,RPC,0:Parameter) möglich.".into()))?;
                let (_, antwort) = self.ruf_roh(nr, &p, if rpc::ist_lang(nr) { ZEIT_LANG } else { ZEIT_MESSEN })?;
                let _ = self.tx.send(Meldung::RohAntwort(nr, antwort));
                // Der Befehl kann die Einstellungen verändert haben
                self.angewandt = None;
                self.zusatz.clear();
            }
            Auftrag::Pruefung => {
                self.zusatz.clear();
                self.pruefe_geraet()?;
            }
            Auftrag::TastenTest { icon_laeuft } => {
                self.zusatz.clear();
                self.pruefe_taste(*icon_laeuft)?;
            }
        }
        Ok(())
    }

    fn setze_modus(&mut self, m: MessModus) -> Erg<()> {
        self.ruf(geocom::RPC_BAP_SET_TARGET_TYPE, if m == MessModus::Prisma { "0" } else { "1" })?;
        self.ruf(geocom::RPC_TMC_SET_EDM_MODE, &m.edm_programm().to_string())?;
        Ok(())
    }

    /// Stellt Ziel, Prismenkonstante und Laserpointer nach der Vorgabe ein (je Verbindung und Änderung einmal).
    fn richte_ein(&mut self) -> Erg<()> {
        let v = self.opt().vorgabe;
        if self.angewandt == Some(v) {
            return Ok(());
        }
        if self.lock_vom_geraet {
            // Zieltyp, EDM-Programm, Prismentyp und Laser umzustellen beendet den LOCK am Instrument: nur prüfen
            if v.modus == MessModus::Prisma && !self.prismenkonstante_stimmt(v.prismenkonstante_mm)? {
                return Err(Fehler::Text(format!(
                    "Prismenkonstante am Instrument weicht von {:.1} mm ab – bei LOCK am Instrument stellt das Feldbuch nichts um. Prisma am Instrument einstellen oder LOCK aus.",
                    v.prismenkonstante_mm
                )));
            }
            return Ok(());
        }
        let lief = self.tracking;
        self.stoppe_tracking()?;
        if v.modus != MessModus::Prisma && self.verfolgt {
            self.lock_aus()?;
        }
        self.setze_modus(v.modus)?;
        if v.modus == MessModus::Prisma {
            self.setze_prismenkonstante(v.prismenkonstante_mm)?;
        }
        if self.versuch(geocom::RPC_EDM_LASERPOINTER, if v.laser_an { "1" } else { "0" })?.is_some() {
            self.laser_an = v.laser_an;
            let _ = self.tx.send(Meldung::Laser(Ok(v.laser_an)));
        }
        let _ = self.tx.send(Meldung::Modus(Ok(v.modus)));
        self.angewandt = Some(v);
        self.hinweis(format!("Gerät eingestellt: {}", v.text()));
        if lief && self.verfolgt {
            self.starte_tracking()?;
        }
        Ok(())
    }

    fn prismenkonstante_stimmt(&mut self, soll_mm: f64) -> Erg<bool> {
        let a = self.versuch(geocom::RPC_TMC_GET_PRISM_CORR, "")?;
        let ist = a.and_then(|a| a.daten.first()?.trim().parse::<f64>().ok());
        Ok(ist.is_some_and(|m| (m * 1000.0 - soll_mm).abs() <= PRISMA_TOLERANZ_MM))
    }

    /// Das iCR70 lehnt TMC_SetPrismCorr ab: nur bei Abweichung setzen, sonst über den Prismentyp, und stets zurücklesen.
    fn setze_prismenkonstante(&mut self, soll_mm: f64) -> Erg<()> {
        if self.prismenkonstante_stimmt(soll_mm)? {
            return Ok(());
        }
        if self.versuch(geocom::RPC_TMC_SET_PRISM_CORR, &format!("{:.4}", soll_mm / 1000.0))?.is_some() && self.prismenkonstante_stimmt(soll_mm)? {
            return Ok(());
        }
        if let Some(typ) = rpc::prismentyp(soll_mm)
            && self.versuch(rpc::SET_PRISM_TYPE, &typ.to_string())?.is_some()
            && self.prismenkonstante_stimmt(soll_mm)?
        {
            return Ok(());
        }
        Err(Fehler::Text(format!("Prismenkonstante {soll_mm:.1} mm lässt sich am Gerät nicht einstellen – Prisma am Instrument und im Programm vergleichen.")))
    }

    fn fahre(&mut self, hz_gon: f64, v_gon: f64) -> Erg<()> {
        self.zustand(Zustand::Faehrt);
        match self.ruf(rpc::POSITION, &position(hz_gon, v_gon)) {
            Err(Fehler::Rc(rpc::RC_NICHT_VERFUEGBAR)) => self.fahre_mit_motor(hz_gon * GON_ZU_RAD, v_gon * GON_ZU_RAD),
            e => e.map(|_| ()),
        }
    }

    /// Anfahren ohne AUT_MakePositioning: drehen, Winkel lesen, abbremsen. Der Motor wird in jedem Fall angehalten.
    fn fahre_mit_motor(&mut self, hz: f64, v: f64) -> Erg<()> {
        if !(FAHRT_STEIL..=std::f64::consts::PI - FAHRT_STEIL).contains(&v) {
            return Err(Fehler::Text("Zielrichtung zu steil – nicht angefahren.".into()));
        }
        self.hinweis("Positionieren nicht verfügbar – Anfahren über die Motorgeschwindigkeit");
        let ergebnis = self.regle_richtung(hz, v);
        if self.motor_an {
            let _ = self.versuch(rpc::MOT_VELOCITY, "0,0");
            let halt = self.ruf(rpc::MOT_STOP, rpc::MOT_NORMAL);
            if ergebnis.is_ok() {
                halt?;
            }
        }
        let rest = ergebnis?;
        self.hinweis(format!("Richtung angefahren, Abweichung {:.1} cgon", rest / GON_ZU_RAD * 100.0));
        Ok(())
    }

    fn regle_richtung(&mut self, hz: f64, v: f64) -> Erg<f64> {
        use std::f64::consts::{PI, TAU};
        self.ruf(rpc::MOT_START, rpc::MOT_OCONST)?;
        let bis = Instant::now() + FAHRT_ZEIT;
        let mut bester = f64::INFINITY;
        loop {
            self.pruefe_abbruch()?;
            let (d_hz, d_v) = self.abstand_zur_richtung(hz, v, PI, TAU)?;
            let rest = d_hz.abs().max(d_v.abs());
            if rest <= FAHRT_GENAU {
                // Erst nach dem Ausschwingen gilt die Richtung als erreicht
                self.ruf(rpc::MOT_VELOCITY, "0,0")?;
                thread::sleep(Duration::from_millis(300));
                let (d_hz, d_v) = self.abstand_zur_richtung(hz, v, PI, TAU)?;
                let rest = d_hz.abs().max(d_v.abs());
                if rest <= 2.0 * FAHRT_GENAU {
                    return Ok(rest);
                }
                continue;
            }
            bester = bester.min(rest);
            if rest > bester + FAHRT_FALSCH {
                return Err(Fehler::Text("Instrument dreht vom Ziel weg – angehalten.".into()));
            }
            if Instant::now() >= bis {
                return Err(Fehler::Text(format!("Richtung nach {} s nicht erreicht – angehalten.", FAHRT_ZEIT.as_secs())));
            }
            self.ruf(rpc::MOT_VELOCITY, &format!("{:.5},{:.5}", fahrtempo(d_hz), fahrtempo(d_v)))?;
        }
    }

    /// Restdrehung (Hz, V) [rad]; steht das Fernrohr in Lage II, gilt die Zielrichtung in Lage II.
    fn abstand_zur_richtung(&mut self, hz: f64, v: f64, pi: f64, voll: f64) -> Erg<(f64, f64)> {
        let m = self.lies(geocom::RPC_TMC_GET_ANGLE, "0", ZEIT_KURZ)?;
        let (Some(ist_hz), Some(ist_v)) = (m.hz_gon, m.v_gon) else {
            return Err(Fehler::Text("Keine Winkel vom Gerät – angehalten.".into()));
        };
        self.status(|s| s.winkel = Some((ist_hz, ist_v)));
        let (ist_hz, ist_v) = (ist_hz * GON_ZU_RAD, ist_v * GON_ZU_RAD);
        let (hz, v) = if ist_v > pi { (hz + pi, voll - v) } else { (hz, v) };
        Ok(((hz - ist_hz + pi).rem_euclid(voll) - pi, v - ist_v))
    }

    fn fahre_an(&mut self, hz: f64, v: f64, suchen: bool) -> Erg<String> {
        self.lock_aus()?;
        self.fahre(hz, v)?;
        if !suchen {
            return Ok("Richtung angefahren".into());
        }
        self.prisma_noetig()?;
        self.letzte = None;
        self.hinweis("Sollrichtung angefahren – warte auf das Prisma");
        let bis = Instant::now() + WARTEN_PRISMA;
        loop {
            match self.suche(false) {
                Ok(()) => return Ok("Sollrichtung angefahren, Prisma eingerastet".into()),
                Err(e) if ist_hart(&e) || Instant::now() >= bis => return Err(e),
                Err(_) => {}
            }
            self.pruefe_abbruch()?;
            thread::sleep(Duration::from_millis(300));
            self.fahre(hz, v)?;
        }
    }

    fn messe(&mut self, zielhoehe: f64) -> Erg<TachymeterMessung> {
        self.bemerke_lock_am_geraet()?;
        self.richte_ein()?;
        let o = self.opt();
        if self.verfolgt {
            if self.lockstatus()? != rpc::LOCKED_IN {
                return Err(Fehler::Text("Prisma ist nicht eingerastet – Messung nicht ausgeführt.".into()));
            }
            if o.stillstand_warten {
                self.warte_auf_stillstand(&o)?;
            }
        } else if o.vorgabe.modus == MessModus::Prisma && o.atr_vor_messung {
            if sperre(&self.g.status).hat_lock {
                self.zustand(Zustand::Sucht);
                self.atr_ein()?;
                match self.ruf_lock(rpc::FINE_ADJUST, FEINSUCHE) {
                    Ok(_) => {}
                    // Ohne ATR-Freischaltung wird trotzdem gemessen
                    Err(Fehler::Gesperrt(nr)) => self.hinweis(format!("Info: gemessen wird ohne ATR. {}", lock_fehlt(nr))),
                    Err(e) => return Err(e),
                }
            } else {
                self.hinweis("ATR nicht verfügbar – gemessen wird ohne automatische Feinanzielung");
            }
        }
        self.zustand(Zustand::Misst);
        // Unter LOCK und ohne LOCK/ATR: den aktuellen Wert der laufenden Messung übernehmen (wie iCON build und der
        // ICR70-Test). Unter LOCK kein Anhalten, kein EDM-Wechsel und kein Löschen der Strecke – das beendet den LOCK.
        let mit_atr = o.atr_vor_messung && sperre(&self.g.status).hat_lock && self.gesperrt_durch.is_none() && !self.lock_vom_geraet;
        let ergebnis = if self.verfolgt || (!mit_atr && self.dauer_gewuenscht()) {
            self.messe_laufend(&o, zielhoehe)
        } else {
            self.stoppe_tracking()?;
            self.messe_stehend(&o, zielhoehe)
        };
        // Bei Erfolg folgen Piepton und Neustart des Trackings erst nach der Übergabe an die Oberfläche
        if ergebnis.is_err() && !matches!(ergebnis, Err(Fehler::Leitung(_))) {
            self.nach_messung(false);
        }
        ergebnis
    }

    /// Nach einer Messung: Tracking unter LOCK wieder starten, dann Piepton.
    fn nach_messung(&mut self, gut: bool) {
        // Das Ergebnis geht vor: scheitert nur das Danach, wird es im nächsten Takt nachgeholt
        if self.verfolgt && !self.tracking && self.starte_tracking().is_err() {
            self.tracking_neu = true;
        }
        let _ = self.versuch(if gut { geocom::RPC_BMM_BEEP_NORMAL } else { geocom::RPC_BMM_BEEP_ALARM }, "");
    }

    fn warte_auf_stillstand(&mut self, o: &Optionen) -> Erg<()> {
        if !self.tracking {
            self.starte_tracking()?;
        }
        self.hinweis("Warte auf Stillstand des Prismas …");
        self.stillstand.leeren();
        let bis = Instant::now() + WARTEN_STILLSTAND;
        while !self.stillstand.ruhig(o.stillstand_lage_mm, o.stillstand_hoehe_mm) {
            self.pruefe_abbruch()?;
            if Instant::now() >= bis {
                return Err(Fehler::Text(format!("Prisma steht nicht ruhig ({} s) – Messung nicht ausgeführt.", WARTEN_STILLSTAND.as_secs())));
            }
            if self.lockstatus()? != rpc::LOCKED_IN {
                return Err(Fehler::Text("Prisma während des Wartens verloren – Messung nicht ausgeführt.".into()));
            }
            self.lies_live()?;
            thread::sleep(TAKT / 2);
        }
        Ok(())
    }

    /// Standardmessung (ggf. mehrfach, gemittelt) mit Zusatzdaten.
    fn messe_stehend(&mut self, o: &Optionen, zielhoehe: f64) -> Erg<TachymeterMessung> {
        let mut werte = Vec::new();
        for _ in 0..o.anzahl.clamp(1, 20) {
            self.pruefe_abbruch()?;
            self.ruf_mit(geocom::RPC_TMC_DO_MEASURE, "1,1", ZEIT_MESSEN)?;
            let m = self.lies(geocom::RPC_TMC_GET_SIMPLE_MEA, "5000,1", ZEIT_MESSEN)?;
            if self.verfolgt && self.lockstatus()? != rpc::LOCKED_IN {
                return Err(Fehler::Text("Prisma während der Messung verloren – Messung verworfen.".into()));
            }
            if gueltige_strecke(&m).is_none() || m.hz_gon.is_none() || m.v_gon.is_none() {
                return Err(Fehler::Text("Messung ohne Strecke.".into()));
            }
            werte.push(m);
        }
        // Die Strecke im Gerät löschen: „Messung speichern“ darf sie später nicht mit neuen Winkeln übernehmen
        self.versuch(geocom::RPC_TMC_DO_MEASURE, "3,1")?;
        let mut m = mittel(&werte);
        self.ergaenze_zusatzdaten(&mut m)?;
        m.zielhoehe_m = Some(zielhoehe);
        m.lock_status = Some(if self.verfolgt { "LOCKED_IN" } else { "AUS" }.into());
        Ok(m)
    }

    /// „Messung speichern“: übernimmt die am Gerät anliegenden Messdaten, ohne eine Messung auszulösen.
    /// Das setzt eine laufende Streckenmessung voraus (Dauermessung des Feldbuchs, LOCK oder vom Gerät selbst).
    fn uebernimm(&mut self, zielhoehe: f64) -> Erg<TachymeterMessung> {
        self.bemerke_lock_am_geraet()?;
        self.richte_ein()?;
        self.zustand(Zustand::Misst);
        let frisch = self.letzte_messung.take().filter(|(_, zeit)| zeit.elapsed() <= LIVE_HOECHSTALTER);
        let m = if let Some((m, zeit)) = frisch {
            self.roh('#', &format!("Speichern: laufender Wert übernommen ({} ms alt)", zeit.elapsed().as_millis()));
            m
        } else if self.verfolgt {
            // Unter LOCK: der nächste Wert der laufenden Verfolgung (startet sie ggf. wie der ICR70-Test)
            let o = Optionen { anzahl: 1, ..self.opt() };
            let mut m = self.messe_laufend(&o, zielhoehe)?;
            m.bemerkung = "gespeichert ohne neue Messung (anliegende Messdaten)".into();
            return Ok(m);
        } else {
            let m = match self.lies(geocom::RPC_TMC_GET_SIMPLE_MEA, "300,1", ZEIT_KURZ) {
                Ok(m) => Some(m),
                Err(Fehler::Rc(_)) => None,
                Err(e) => return Err(e),
            };
            m.filter(|m| gueltige_strecke(m).is_some() && m.hz_gon.is_some() && m.v_gon.is_some()).ok_or_else(|| {
                Fehler::Text("Keine anliegende Strecke – das Gerät misst nicht laufend. Bitte „Messen“ benutzen.".into())
            })?
        };
        let mut m = m;
        self.ergaenze_zusatzdaten(&mut m)?;
        m.zielhoehe_m = Some(zielhoehe);
        m.lock_status = Some(if self.verfolgt { "LOCKED_IN" } else { "AUS" }.into());
        m.bemerkung = "gespeichert ohne neue Messung (anliegende Messdaten)".into();
        self.letzte_bewegung.0 = Instant::now();
        Ok(m)
    }

    /// Verwirft zwischengespeicherte Zusatzdaten, die der Befehl `nr` verändern kann.
    fn verwirf_zusatz(&mut self, nr: i32) {
        let betroffen: &[i32] = match nr {
            geocom::RPC_TMC_SET_EDM_MODE => &[geocom::RPC_TMC_GET_EDM_MODE],
            geocom::RPC_TMC_SET_ATM_CORR => &[geocom::RPC_TMC_GET_ATM_CORR],
            geocom::RPC_TMC_SET_PRISM_CORR | rpc::SET_PRISM_TYPE | geocom::RPC_BAP_SET_TARGET_TYPE => &ZUSATZ_FEST,
            _ => return,
        };
        self.zusatz.retain(|(n, _)| !betroffen.contains(n));
    }

    /// Liest die zwischengespeicherten Zusatzdaten neu (Ablehnung oder Schweigen des Geräts wird hingenommen).
    fn lies_zusatz(&mut self) -> Erg<()> {
        self.zusatz.clear();
        for nr in ZUSATZ_FEST {
            match self.lies(nr, "", ZEIT_KURZ) {
                Ok(z) => self.zusatz.push((nr, z)),
                Err(Fehler::Rc(_) | Fehler::Zeit(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Neigung (je Messung) sowie Atmosphäre, EDM-Programm und Prismenkonstante (zwischengespeichert) zur Messung.
    fn ergaenze_zusatzdaten(&mut self, m: &mut TachymeterMessung) -> Erg<()> {
        for nr in std::iter::once(geocom::RPC_TMC_GET_ANGLE1).chain(ZUSATZ_FEST) {
            let gespeichert = self.zusatz.iter().find(|(n, _)| *n == nr).map(|(_, z)| z.clone());
            let z = match gespeichert {
                Some(z) => z,
                None => match self.lies(nr, if nr == geocom::RPC_TMC_GET_ANGLE1 { "1" } else { "" }, ZEIT_KURZ) {
                    Ok(z) => {
                        if nr != geocom::RPC_TMC_GET_ANGLE1 {
                            self.zusatz.push((nr, z.clone()));
                        }
                        z
                    }
                    Err(Fehler::Rc(_) | Fehler::Zeit(_)) => continue,
                    Err(e) => return Err(e),
                },
            };
            m.rohdaten.push_str(&format!("{ROH_TRENNER}{}", z.rohdaten));
            match nr {
                geocom::RPC_TMC_GET_ANGLE1 => {
                    m.kreuz_neigung_rad = z.kreuz_neigung_rad;
                    m.laengs_neigung_rad = z.laengs_neigung_rad;
                }
                geocom::RPC_TMC_GET_ATM_CORR => {
                    m.atm_lambda_m = z.atm_lambda_m;
                    m.atm_druck_mbar = z.atm_druck_mbar;
                    m.atm_temp_trock_c = z.atm_temp_trock_c;
                    m.atm_temp_feucht_c = z.atm_temp_feucht_c;
                    m.atm_ppm = z.atm_ppm;
                }
                geocom::RPC_TMC_GET_EDM_MODE => {
                    m.edm_modus = z.edm_modus;
                    m.edm_modus_roh = z.edm_modus_roh;
                }
                _ => m.prismenkonstante_mm = z.prismenkonstante_mm,
            }
        }
        Ok(())
    }

    // ── LOCK-Tasten-Test ─────────────────────────────────────────────────────

    /// Zeichnet auf, ob sich beim Drücken der LOCK-Taste ein lesbarer Zustand ändert: mit Abfragen, bei ruhender
    /// Leitung und mit Motorregler für Handbedienung. Schaltet selbst kein LOCK und verstellt keine Messeinstellung.
    fn pruefe_taste(&mut self, icon_laeuft: bool) -> Erg<()> {
        let mut b = format!(
            "LOCK-Tasten-Test  {}\r\nGerät: {}\r\niCON läuft laut Bediener: {}\r\n",
            chrono::Local::now().format("%d.%m.%Y %H:%M:%S"),
            sperre(&self.g.status).geraet,
            if icon_laeuft { "ja" } else { "nein" }
        );
        let ergebnis = self.beobachte_taste(&mut b);
        if let Err(e) = &ergebnis {
            b.push_str(&format!("TEST BEENDET: {}\r\n", e.text()));
        }
        let _ = self.tx.send(Meldung::Pruefbericht(b));
        ergebnis?;
        self.hinweis("LOCK-Tasten-Test beendet");
        Ok(())
    }

    fn beobachte_taste(&mut self, b: &mut String) -> Erg<()> {
        let dauer = if cfg!(test) { Duration::from_millis(300) } else { Duration::from_secs(20) };
        let takt = dauer / 40;
        for (nr, (titel, abfragen)) in [("mit laufenden Abfragen", true), ("Leitung ruht", false), ("Motorregler auf Handbedienung (6001,2)", true)].into_iter().enumerate() {
            if nr == 2 {
                let (_, z) = self.ruf_roh(rpc::MOT_START, rpc::MOT_MANUPOS, ZEIT_KURZ)?;
                b.push_str(&format!("\r\n6001(2) -> {z}\r\n"));
            }
            self.hinweis(format!("Phase {} von 3 ({} s): LOCK-Taste am Instrument drücken, dann das Prisma langsam bewegen", nr + 1, dauer.as_secs()));
            b.push_str(&format!("\r\nPhase {}: {titel}\r\n", nr + 1));
            self.lies_tastenzustand(b)?;
            let bis = Instant::now() + dauer;
            let mut naechste = Instant::now() + takt;
            while Instant::now() < bis {
                self.pruefe_abbruch()?;
                // Auch unverlangte Zeilen des Geräts festhalten
                if let Some(z) = self.zeile_empfangen(Duration::from_millis(20))? {
                    b.push_str(&format!("{}  UNVERLANGT: {z}\r\n", chrono::Local::now().format("%H:%M:%S%.3f")));
                }
                if abfragen && Instant::now() >= naechste {
                    naechste = Instant::now() + takt;
                    self.lies_tastenzustand(b)?;
                }
            }
            self.lies_tastenzustand(b)?;
        }
        Ok(())
    }

    /// Eine Zeile mit LOCK-Schalter, ATR-Schalter, LOCK-Status und Winkeln.
    fn lies_tastenzustand(&mut self, b: &mut String) -> Erg<()> {
        b.push_str(&chrono::Local::now().format("%H:%M:%S%.3f").to_string());
        for (name, nr, p) in [("LOCK", rpc::GET_LOCK, ""), ("ATR", rpc::GET_ATR, ""), ("Status", rpc::GET_LOCK_STATUS, ""), ("Winkel", geocom::RPC_TMC_GET_ANGLE, "0")] {
            match self.ruf_roh(nr, p, ZEIT_KURZ) {
                Ok((a, _)) => b.push_str(&format!("  {name}={}:{}", a.rc, a.daten.join(","))),
                Err(Fehler::Zeit(_)) => b.push_str(&format!("  {name}=keine Antwort")),
                Err(e) => return Err(e),
            }
        }
        b.push_str("\r\n");
        Ok(())
    }

    // ── ATR/LOCK-Test ────────────────────────────────────────────────────────

    /// Probiert alle benutzten Befehle am Gerät und schreibt einen Bericht (Zielverfolgung.md, Phase 0).
    fn pruefe_geraet(&mut self) -> Erg<()> {
        self.lock_aus()?;
        self.angewandt = None;
        let edm = self.opt().vorgabe.modus.edm_programm().to_string();
        let mut b = format!(
            "ATR/LOCK-Test  {}\r\nGerät: {}\r\nTransaktionsnummer wird zurückgemeldet: {}\r\n\r\n",
            chrono::Local::now().format("%d.%m.%Y %H:%M:%S"),
            sperre(&self.g.status).geraet,
            if self.echo { "ja" } else { "nein" }
        );
        let (hz, v) = match self.lies(geocom::RPC_TMC_GET_ANGLE, "0", ZEIT_KURZ) {
            Ok(m) => m.hz_gon.zip(m.v_gon).ok_or_else(|| Fehler::Text("ATR/LOCK-Test: keine Winkel vom Gerät".into()))?,
            Err(e) => return Err(e),
        };
        let hier = position(hz, v);
        let schritte: [(&str, i32, &str); 42] = [
            ("Firmware", rpc::SW_VERSION, ""),
            ("Name", rpc::INSTRUMENT_NAME, ""),
            ("Seriennummer", rpc::INSTRUMENT_NO, ""),
            ("Akku", rpc::CHECK_POWER, ""),
            ("Winkel und Neigung", 2003, "1"),
            ("Zieltyp Prisma", 17021, "0"),
            ("Atmosphäre", 2029, ""),
            ("Prismenkonstante", 2023, ""),
            ("Prismentyp", rpc::GET_PRISM_TYPE, ""),
            ("Prismentyp (neu)", 17031, ""),
            ("ATR-Zustand", rpc::GET_ATR, ""),
            ("LOCK-Zustand", rpc::GET_LOCK, ""),
            ("Positionieren auf der Stelle", rpc::POSITION, &hier),
            ("Motor starten", rpc::MOT_START, rpc::MOT_OCONST),
            ("Geschwindigkeit 0", rpc::MOT_VELOCITY, "0,0"),
            ("Motor anhalten", rpc::MOT_STOP, rpc::MOT_NORMAL),
            ("ATR ein", rpc::SET_ATR, "1"),
            ("Feinanzielung", rpc::FINE_ADJUST, FEINSUCHE),
            ("LOCK ein", rpc::SET_LOCK, "1"),
            ("Feinanzielung mit LOCK", rpc::FINE_ADJUST, FEINSUCHE),
            ("Einrasten", rpc::LOCK_IN, ""),
            ("LOCK-Status (1 = eingerastet)", rpc::GET_LOCK_STATUS, ""),
            ("EDM laufend (7)", 2020, "7"),
            ("Messung starten", 2008, "1,1"),
            ("laufende Messung 1", 2108, "1000,1"),
            ("laufende Messung 2", 2108, "1000,1"),
            ("laufende Messung 3", 2108, "1000,1"),
            ("laufende Messung 4", 2108, "1000,1"),
            ("laufende Messung 5", 2108, "1000,1"),
            ("laufende Messung 6", 2108, "1000,1"),
            ("laufende Messung 7", 2108, "1000,1"),
            ("laufende Messung 8", 2108, "1000,1"),
            ("Messung beenden", 2008, "3,1"),
            ("EDM zurück", 2020, &edm),
            ("Standardmessung", 2008, "1,1"),
            ("Ergebnis (Strecke = Wert 3)", 2108, "5000,1"),
            ("GetFullMeas (wo steht die Strecke?)", 2167, "5000,1"),
            ("Messung löschen", 2008, "3,1"),
            ("LOCK aus", rpc::SET_LOCK, "0"),
            ("Suche im Fenster", rpc::SEARCH, FENSTER),
            ("SpeedSearch ohne Bereich", rpc::PS_ENABLE_RANGE, "0"),
            ("SpeedSearch", rpc::PS_SEARCH_NEXT, "1,0"),
        ];
        for (name, nr, p) in schritte {
            self.pruefe_abbruch()?;
            self.status(|s| s.meldung = format!("ATR/LOCK-Test: {name}"));
            let t = Instant::now();
            let ergebnis = self.ruf_roh(nr, p, if rpc::ist_lang(nr) { ZEIT_LANG } else { ZEIT_MESSEN });
            b.push_str(&match ergebnis {
                Ok((a, z)) => {
                    let bew = if a.rc == 0 { "OK".to_string() } else { rpc::fehler_text(a.rc) };
                    format!("{name:<38} RPC {nr:<6} {:>6} ms  {bew}\r\n      {z}\r\n", t.elapsed().as_millis())
                }
                Err(Fehler::Zeit(_)) => format!("{name:<38} RPC {nr:<6}  KEINE ANTWORT\r\n"),
                Err(e) => {
                    // Auch ein abgebrochener Test liefert seinen Teilbericht
                    b.push_str(&format!("{name:<38} RPC {nr:<6}  TEST BEENDET: {}\r\n", e.text()));
                    let _ = self.tx.send(Meldung::Pruefbericht(b));
                    return Err(e);
                }
            });
        }
        self.lock_aus()?;
        let _ = self.tx.send(Meldung::Pruefbericht(b));
        self.hinweis("ATR/LOCK-Test beendet");
        Ok(())
    }
}

/// Geschwindigkeit [rad/s] zu einer Restdrehung [rad].
fn fahrtempo(d: f64) -> f64 {
    if d.abs() <= FAHRT_GENAU / 2.0 { 0.0 } else { (d * FAHRT_VERSTAERKUNG).abs().clamp(FAHRT_MIN, FAHRT_MAX).copysign(d) }
}

fn position(hz_gon: f64, v_gon: f64) -> String {
    format!("{:.10},{:.10},0,0,0", hz_gon.rem_euclid(400.0) * GON_ZU_RAD, v_gon * GON_ZU_RAD)
}

/// Strecke, sofern wirklich gemessen (GRC 1285 liefert nur Winkel).
fn gueltige_strecke(m: &TachymeterMessung) -> Option<f64> {
    m.schraegstrecke_m.filter(|s| *s > 0.0 && m.return_code != Some(1285))
}

/// Mittel mehrerer Messungen (Hz über den Vollkreis).
fn mittel(w: &[TachymeterMessung]) -> TachymeterMessung {
    let mut m = w[0].clone();
    if w.len() > 1 {
        let n = w.len() as f64;
        let hz0 = w[0].hz_gon.unwrap_or(0.0);
        let d_hz = w.iter().map(|x| (x.hz_gon.unwrap_or(hz0) - hz0 + 200.0).rem_euclid(400.0) - 200.0).sum::<f64>() / n;
        let v = w.iter().filter_map(|x| x.v_gon).sum::<f64>() / n;
        let s = w.iter().filter_map(|x| x.schraegstrecke_m).sum::<f64>() / n;
        m.hz_gon = Some((hz0 + d_hz).rem_euclid(400.0));
        m.v_gon = Some(v);
        m.schraegstrecke_m = Some(s);
        m.horizontalstrecke_m = Some(s * (v * GON_ZU_RAD).sin());
        m.hoehenunterschied_m = Some(s * (v * GON_ZU_RAD).cos());
        m.rohdaten = w.iter().map(|x| x.rohdaten.trim()).collect::<Vec<_>>().join(ROH_TRENNER);
        m.bemerkung = format!("Mittel aus {} Messungen", w.len());
    }
    m
}

#[cfg(test)]
mod tests {
    use super::super::simulation::{GeteilteWelt, SimLeitung, Welt};
    use super::*;

    fn optionen() -> Optionen {
        Optionen {
            vorgabe: Vorgabe { modus: MessModus::Prisma, prismenkonstante_mm: 0.0, laser_an: false },
            dauermessung: false,
            atr_vor_messung: false,
            stillstand_warten: true,
            stillstand_lage_mm: 3.0,
            stillstand_hoehe_mm: 5.0,
            anzahl: 1,
            weiterverfolgen: true,
            sprungwarnung: true,
            pause_nach: Duration::ZERO,
            winkel_lesen: true,
            neigung_lesen: false,
            rohlog: None,
        }
    }

    fn starte(o: Optionen, f: impl FnOnce(&mut Welt)) -> (Dienst, GeteilteWelt) {
        let welt = GeteilteWelt::default();
        f(&mut welt.lock().unwrap());
        let w = Arc::clone(&welt);
        let oeffner: Oeffner = Box::new(move || {
            if w.lock().unwrap().unterbrochen {
                return Err("aus".into());
            }
            Ok(Box::new(SimLeitung::neu(Arc::clone(&w))) as Box<dyn Leitung>)
        });
        (Dienst::starte(oeffner, o), welt)
    }

    #[track_caller]
    fn warte(s: u64, mut f: impl FnMut() -> bool) {
        let bis = Instant::now() + Duration::from_secs(s);
        while !f() {
            assert!(Instant::now() < bis, "Zeit überschritten");
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn eingerastet(o: Optionen, f: impl FnOnce(&mut Welt)) -> (Dienst, GeteilteWelt) {
        let (d, w) = starte(o, f);
        d.sende(Auftrag::Einrasten { rundum: true });
        warte(10, || d.status().live.is_some() && !d.beschaeftigt());
        (d, w)
    }

    #[test]
    fn einrasten_in_der_leica_reihenfolge() {
        let (d, w) = eingerastet(optionen(), |_| {});
        let p = w.lock().unwrap().protokoll.clone();
        let pos = |muster: &str| p.iter().position(|z| z.starts_with(muster)).unwrap_or_else(|| panic!("{muster} fehlt"));
        let atr = pos("%R1Q,18005,");
        let fein = p.iter().skip(atr).position(|z| z.starts_with("%R1Q,9037,")).unwrap() + atr;
        let lock = p.iter().skip(fein).position(|z| z.starts_with("%R1Q,18007,") && z.ends_with(":1")).unwrap() + fein;
        let lock_in = p.iter().skip(lock).position(|z| z.starts_with("%R1Q,9013,")).unwrap() + lock;
        assert!(atr < fein && fein < lock && lock < lock_in);
        assert!(p[lock_in..].iter().any(|z| z.starts_with("%R1Q,6021,")));
        assert_eq!(d.status().zustand, Zustand::Eingerastet);
    }

    #[test]
    fn abgelehnte_lesebefehle_sperren_lock_nicht() {
        // Firmware, die 18008 und 6021 mit GRC 27 ablehnt, ATR und LOCK aber ausführt
        let (d, w) = eingerastet(optionen(), |w| {
            w.abgelehnt = vec![(rpc::GET_LOCK, 27), (rpc::GET_LOCK_STATUS, 27)];
        });
        assert!(d.status().hat_lock && !d.status().lock_gesperrt);
        assert!(d.status().verfolgt);
        assert!(w.lock().unwrap().protokoll.iter().any(|z| z.starts_with("%R1Q,9013,")));
        d.sende(Auftrag::Messen(1.5));
        assert!(messung(&d).unwrap().schraegstrecke_m.is_some());
    }

    #[test]
    fn lock_taste_wird_trotz_grc27_uebernommen_und_nie_abgeschaltet() {
        // iCR70 wie im Feld: 6021 und alle Steuerbefehle mit GRC 27, 18008 lesbar
        let (d, w) = starte(Optionen { dauermessung: true, ..optionen() }, |w| {
            w.abgelehnt = [rpc::GET_LOCK_STATUS, rpc::FINE_ADJUST, rpc::SET_LOCK, rpc::LOCK_IN, rpc::SET_ATR, rpc::SEARCH, rpc::PS_SEARCH_NEXT]
                .into_iter()
                .map(|nr| (nr, 27))
                .collect();
        });
        warte(5, || d.status().zustand == Zustand::Ruhe);
        // LOCK-Taste am Instrument
        {
            let mut w = w.lock().unwrap();
            w.lock = true;
            w.eingerastet = true;
            w.protokoll.clear();
        }
        warte(5, || d.status().verfolgt);
        d.sende(Auftrag::Messen(1.5));
        assert!(messung(&d).unwrap().schraegstrecke_m.is_some());
        d.sende(Auftrag::Uebernehmen(1.5));
        assert!(messung(&d).unwrap().schraegstrecke_m.is_some());
        d.stopp();
        thread::sleep(Duration::from_millis(400));
        let p = w.lock().unwrap().protokoll.clone();
        assert!(!p.iter().any(|z| z.starts_with("%R1Q,18005,")), "ATR ein würde den LOCK abschalten");
        assert!(!p.iter().any(|z| z.starts_with("%R1Q,18007,") && z.ends_with(":0")), "LOCK aus darf nicht gesendet werden");
        // Am Instrument ausgeschaltet: das Feldbuch folgt
        w.lock().unwrap().lock = false;
        warte(5, || !d.status().verfolgt);
    }

    #[test]
    fn grc27_beim_lock_status_verhindert_messen_und_fast_nicht() {
        // LOCK ist eingerastet, danach lehnt das Gerät 6021 und alle ATR/LOCK-Steuerbefehle mit GRC 27 ab
        let (d, w) = eingerastet(optionen(), |_| {});
        w.lock().unwrap().abgelehnt = [rpc::GET_LOCK_STATUS, rpc::GET_LOCK, rpc::FINE_ADJUST, rpc::SET_LOCK, rpc::LOCK_IN, rpc::SET_ATR]
            .into_iter()
            .map(|nr| (nr, 27))
            .collect();
        d.sende(Auftrag::Messen(1.5));
        assert!(messung(&d).unwrap().schraegstrecke_m.is_some());
        assert!(d.status().meldung.contains("Info") || d.status().verfolgt);
        d.sende(Auftrag::Uebernehmen(1.5));
        assert!(messung(&d).unwrap().schraegstrecke_m.is_some());
    }

    #[test]
    fn abgelehnter_steuerbefehl_nennt_den_rpc() {
        let (d, _) = starte(optionen(), |w| w.abgelehnt = vec![(rpc::LOCK_IN, 27)]);
        warte(5, || d.status().zustand == Zustand::Ruhe);
        d.sende(Auftrag::Einrasten { rundum: true });
        warte(5, || !d.beschaeftigt());
        let st = d.status();
        assert!(st.lock_gesperrt && !st.hat_lock && !st.verfolgt);
        assert!(st.meldung.contains("RPC 9013"), "{}", st.meldung);
    }

    #[test]
    fn lock_taste_am_geraet_wird_uebernommen() {
        let (d, w) = starte(optionen(), |_| {});
        warte(5, || d.status().zustand == Zustand::Ruhe);
        // LOCK-Taste: das Gerät sucht selbst und rastet ein
        {
            let mut w = w.lock().unwrap();
            w.atr = true;
            w.lock = true;
            w.eingerastet = true;
        }
        warte(5, || d.status().verfolgt && d.status().live.is_some());
        assert_eq!(d.status().zustand, Zustand::Eingerastet);
    }

    fn messung(d: &Dienst) -> Result<TachymeterMessung, String> {
        let mut erg = None;
        warte(25, || {
            while let Some(m) = d.naechste_meldung() {
                if let Meldung::Messung(r) = m {
                    erg = Some(*r);
                }
            }
            erg.is_some()
        });
        erg.unwrap()
    }

    #[test]
    fn rastet_ein_verfolgt_und_misst() {
        let (d, w) = eingerastet(Optionen { anzahl: 3, ..optionen() }, |_| {});
        assert!(d.status().geraet.contains("999999"));
        d.sende(Auftrag::Messen(1.5));
        let m = messung(&d).unwrap();
        assert!((m.schraegstrecke_m.unwrap() - w.lock().unwrap().polar().2).abs() < 1e-3);
        assert_eq!(m.lock_status.as_deref(), Some("LOCKED_IN"));
        // Unter LOCK wird aus der laufenden Verfolgung gemessen: kein Wechsel des EDM-Programms
        assert_eq!(m.edm_modus_roh, Some(EDM_LAUFEND));
        assert!(m.bemerkung.contains('3'));
        warte(5, || d.status().zustand == Zustand::Eingerastet && w.lock().unwrap().edm == EDM_LAUFEND);
    }

    #[test]
    fn schweigen_nach_der_lock_taste_schliesst_die_leitung_nicht() {
        // iCR70: Nach der LOCK-Taste antwortet das Gerät eine Weile nicht; Schließen und Neuverbinden beendet den LOCK
        let (d, w) = starte(optionen(), |w| {
            w.lock_empfindlich = true;
            w.abgelehnt = vec![(rpc::GET_LOCK_STATUS, 27)];
        });
        warte(5, || d.status().zustand == Zustand::Ruhe);
        {
            let mut w = w.lock().unwrap();
            w.schweigt = true;
            w.lock = true;
            w.eingerastet = true;
        }
        warte(10, || !d.status().verbunden);
        {
            let mut w = w.lock().unwrap();
            w.protokoll.clear();
            w.schweigt = false;
        }
        warte(10, || d.status().verbunden && d.status().verfolgt && d.status().live.is_some());
        d.sende(Auftrag::Messen(1.5));
        assert_eq!(messung(&d).unwrap().lock_status.as_deref(), Some("LOCKED_IN"));
        let w = w.lock().unwrap();
        assert!(!w.protokoll.iter().any(|z| z.starts_with("%R1Q,5004,")), "Leitung wurde neu aufgebaut");
        assert!(w.lock && w.eingerastet, "LOCK am Instrument beendet");
    }

    #[test]
    fn lock_taste_trennt_die_verbindung_messen_und_fast_lassen_den_lock_an() {
        // iCR70: Die LOCK-Taste trennt die Funkverbindung; jede Umstellung danach beendet den LOCK
        let (d, w) = starte(optionen(), |w| {
            w.lock_empfindlich = true;
            w.abgelehnt = [rpc::GET_LOCK_STATUS, rpc::FINE_ADJUST, rpc::SET_LOCK, rpc::LOCK_IN, rpc::SET_ATR]
                .into_iter()
                .map(|nr| (nr, 27))
                .collect();
        });
        warte(5, || d.status().zustand == Zustand::Ruhe);
        {
            let mut w = w.lock().unwrap();
            w.lock = true;
            w.eingerastet = true;
            w.unterbrochen = true;
        }
        warte(5, || d.status().neu_verbinden);
        {
            let mut w = w.lock().unwrap();
            w.protokoll.clear();
            w.unterbrochen = false;
        }
        warte(10, || d.status().verbunden && d.status().verfolgt && d.status().live.is_some());
        d.sende(Auftrag::Messen(1.5));
        let m = messung(&d).unwrap();
        assert!(m.schraegstrecke_m.is_some());
        assert_eq!(m.lock_status.as_deref(), Some("LOCKED_IN"));
        d.sende(Auftrag::Uebernehmen(1.5));
        assert!(messung(&d).unwrap().schraegstrecke_m.is_some());
        thread::sleep(Duration::from_millis(300));
        let w = w.lock().unwrap();
        let p = &w.protokoll;
        for verboten in ["%R1Q,17021,", "%R1Q,1004,", "%R1Q,18005,", "%R1Q,18007,", "%R1Q,17008,"] {
            assert!(!p.iter().any(|z| z.starts_with(verboten)), "{verboten} gesendet");
        }
        assert!(!p.iter().any(|z| z.starts_with("%R1Q,2008,") && z.contains(":3")), "Messung angehalten");
        assert!(!p.iter().any(|z| z.starts_with("%R1Q,2020,") && !z.ends_with(":7") && !z.ends_with(":6")), "EDM-Programm gewechselt");
        assert!(w.lock && w.eingerastet, "LOCK am Instrument beendet");
    }

    #[test]
    fn ohne_transaktionsnummer() {
        let (d, _) = eingerastet(optionen(), |w| w.echo = false);
        assert!(d.status().hat_lock);
    }

    #[test]
    fn verdecktes_oder_bewegtes_prisma_wird_nicht_gemessen() {
        let (d, w) = eingerastet(optionen(), |_| {});
        w.lock().unwrap().sichtbar = false;
        d.sende(Auftrag::Messen(0.0));
        assert!(messung(&d).unwrap_err().contains("nicht eingerastet"));
        {
            let mut w = w.lock().unwrap();
            w.sichtbar = true;
            w.bewegt = true;
        }
        warte(4, || d.status().live.is_some());
        d.sende(Auftrag::Messen(0.0));
        assert!(messung(&d).unwrap_err().contains("ruhig"));
    }

    #[test]
    fn zielverlust_sucht_selbst_und_warnt_vor_sprung() {
        let (d, w) = eingerastet(optionen(), |_| {});
        {
            let mut w = w.lock().unwrap();
            w.eingerastet = false;
            w.prisma = [-30.0, -40.0, 1.0];
        }
        warte(3, || d.status().zustand == Zustand::Vorhersage);
        warte(12, || d.status().live.is_some());
        assert!(d.status().warnung.unwrap().contains("gesprungen"));
    }

    #[test]
    fn kein_ziel_fuehrt_in_die_ruhe() {
        let (d, w) = starte(optionen(), |w| w.sichtbar = false);
        d.sende(Auftrag::Einrasten { rundum: true });
        warte(5, || d.status().verbunden && !d.beschaeftigt());
        assert_eq!(d.status().zustand, Zustand::Ruhe);
        assert!(!w.lock().unwrap().lock);
    }

    #[test]
    fn joystick_haelt_ohne_neue_werte_an() {
        let (d, w) = starte(optionen(), |_| {});
        warte(5, || d.status().verbunden);
        warte(3, || {
            d.joystick(0.3, 0.0);
            w.lock().unwrap().drehung == [0.3, 0.0]
        });
        warte(2, || w.lock().unwrap().drehung == [0.0; 2]);
    }

    /// Verhalten des iCR70 vom 02.12.2026: ATR/LOCK nicht verfügbar, TMC_SetPrismCorr abgelehnt.
    fn ohne_robotik(w: &mut Welt) {
        w.abgelehnt = [18005, 18006, 18007, 6021, 9013, 9027, 9029, 9037, 9048, 9051].map(|n| (n, 27)).to_vec();
        w.abgelehnt.push((2024, 26));
        w.prisma = [1.0, 4.0, 0.1];
        (w.hz, w.v, _) = w.polar();
    }

    #[test]
    fn ohne_freischaltung_wird_gemessen_und_klar_gemeldet() {
        let (d, _) = starte(Optionen { atr_vor_messung: true, ..optionen() }, ohne_robotik);
        d.sende(Auftrag::Messen(1.5));
        assert!(messung(&d).unwrap().schraegstrecke_m.is_some());
        assert!(!d.status().hat_lock && d.status().lock_gesperrt);
        d.sende(Auftrag::Einrasten { rundum: false });
        warte(5, || !d.beschaeftigt());
        assert!(d.status().meldung.contains("Freischaltung"), "{}", d.status().meldung);
    }

    #[test]
    fn prismenkonstante_ueber_den_prismentyp() {
        let mut o = optionen();
        o.vorgabe.prismenkonstante_mm = 23.1;
        let (d, w) = starte(o, ohne_robotik);
        d.sende(Auftrag::Messen(1.5));
        assert!(messung(&d).is_ok());
        assert!((w.lock().unwrap().prismenkonstante - 0.0231).abs() < 1e-9);
    }

    #[test]
    fn falsche_prismenkonstante_wird_nicht_gemessen() {
        let mut o = optionen();
        o.vorgabe.prismenkonstante_mm = -17.5;
        let (d, _) = starte(o, ohne_robotik);
        d.sende(Auftrag::Messen(1.5));
        assert!(messung(&d).unwrap_err().contains("Prismenkonstante"));
    }

    #[test]
    fn stopp_bricht_warten_auf_das_prisma_ab() {
        let (d, w) = starte(optionen(), |w| w.sichtbar = false);
        warte(5, || d.status().verbunden);
        d.sende(Auftrag::Anfahren { hz: 50.0, v: 95.0, suchen: true });
        warte(5, || w.lock().unwrap().protokoll.iter().any(|z| z.starts_with("%R1Q,9029")));
        d.stopp();
        warte(8, || !d.beschaeftigt());
        assert!((w.lock().unwrap().hz - 50.0 * GON_ZU_RAD).abs() < 1e-6);
        assert_eq!(d.status().zustand, Zustand::Ruhe);
        // Danach ist das Gerät wieder normal bedienbar
        w.lock().unwrap().sichtbar = true;
        d.sende(Auftrag::Einrasten { rundum: true });
        warte(8, || d.status().live.is_some());
    }

    #[test]
    fn verspaetete_antwort_wird_nicht_zugeordnet() {
        let (d, w) = eingerastet(optionen(), |_| {});
        for _ in 0..5 {
            // Fremde Transaktionsnummer 0, falsche Strecke
            w.lock().unwrap().stoerzeile = Some("%R1P,0,0:0,1.0,1.5,777.7".into());
            thread::sleep(Duration::from_millis(120));
            assert!(d.status().live.is_none_or(|l| l.s < 100.0));
        }
    }

    #[test]
    fn stummes_geraet_gilt_als_getrennt() {
        let (d, w) = starte(optionen(), |_| {});
        warte(5, || d.status().verbunden);
        w.lock().unwrap().stumm = vec![2107, 0];
        warte(8, || !d.status().verbunden);
        w.lock().unwrap().stumm.clear();
        warte(15, || d.status().verbunden);
    }

    #[test]
    fn nach_abbruch_geht_die_verfolgung_weiter() {
        let (d, w) = eingerastet(optionen(), |_| {});
        w.lock().unwrap().unterbrochen = true;
        warte(5, || d.status().neu_verbinden);
        w.lock().unwrap().unterbrochen = false;
        warte(10, || d.status().live.is_some());
    }

    #[test]
    fn nach_abbruch_ruhe_wenn_so_eingestellt() {
        let (d, w) = eingerastet(Optionen { weiterverfolgen: false, ..optionen() }, |_| {});
        w.lock().unwrap().unterbrochen = true;
        warte(5, || d.status().neu_verbinden);
        w.lock().unwrap().unterbrochen = false;
        warte(10, || d.status().verbunden && d.status().zustand == Zustand::Ruhe && !d.status().verfolgt);
        warte(2, || !w.lock().unwrap().lock);
    }

    #[test]
    fn reflektorlos_schaltet_lock_aus() {
        let (d, w) = eingerastet(optionen(), |_| {});
        d.sende(Auftrag::Modus(MessModus::ReflektorlosKurz));
        warte(8, || !d.beschaeftigt());
        assert!(!w.lock().unwrap().lock);
        assert_eq!(w.lock().unwrap().edm, 5);
        d.sende(Auftrag::Einrasten { rundum: false });
        warte(5, || !d.beschaeftigt());
        assert!(!d.status().verfolgt);
    }

    #[test]
    fn untaetigkeit_haelt_nur_das_tracking_an() {
        let (d, w) = starte(Optionen { pause_nach: Duration::from_secs(1), ..optionen() }, |_| {});
        d.sende(Auftrag::Einrasten { rundum: true });
        warte(8, || d.status().zustand == Zustand::Pause);
        assert!(w.lock().unwrap().eingerastet);
        d.sende(Auftrag::Fortsetzen);
        warte(3, || d.status().live.is_some());
    }

    #[test]
    fn pruefbericht_enthaelt_alle_schritte() {
        let (d, _) = starte(optionen(), |_| {});
        d.sende(Auftrag::Pruefung);
        let mut t = String::new();
        warte(20, || {
            while let Some(m) = d.naechste_meldung() {
                if let Meldung::Pruefbericht(b) = m {
                    t = b;
                }
            }
            !t.is_empty()
        });
        assert!(t.contains("SpeedSearch") && t.contains("GetFullMeas") && !t.contains("KEINE ANTWORT"));
    }

    fn anfahren(d: &Dienst, hz: f64, v: f64) -> Result<String, String> {
        warte(5, || d.status().verbunden);
        d.sende(Auftrag::Anfahren { hz, v, suchen: false });
        ergebnis_anfahren(d)
    }

    fn ergebnis_anfahren(d: &Dienst) -> Result<String, String> {
        let mut erg = None;
        warte(40, || {
            while let Some(m) = d.naechste_meldung() {
                if let Meldung::Anfahren(r) = m {
                    erg = Some(r);
                }
            }
            erg.is_some()
        });
        erg.unwrap()
    }

    #[test]
    fn anfahren_ueber_den_motor() {
        // Funklaufzeit wie am Gerät; kürzester Weg über die Nullrichtung
        let (d, w) = starte(optionen(), |w| {
            ohne_robotik(w);
            w.verzoegerung = Duration::from_millis(60);
            (w.hz, w.v) = (0.3, 1.5);
        });
        anfahren(&d, 380.0, 95.0).unwrap();
        let w = w.lock().unwrap();
        assert!((w.hz - 380.0 * GON_ZU_RAD).abs() < 5e-4 && (w.v - 95.0 * GON_ZU_RAD).abs() < 5e-4, "{} {}", w.hz, w.v);
        assert_eq!(w.drehung, [0.0; 2]);
        assert!(w.protokoll.last().is_some_and(|_| w.protokoll.iter().any(|z| z.contains("%R1Q,6002"))));
    }

    #[test]
    fn falsche_drehrichtung_haelt_an() {
        let (d, w) = starte(optionen(), |w| {
            ohne_robotik(w);
            w.verkehrt = true;
        });
        assert!(anfahren(&d, 100.0, 100.0).unwrap_err().contains("weg"));
        assert_eq!(w.lock().unwrap().drehung, [0.0; 2]);
    }

    #[test]
    fn stopp_haelt_die_motorfahrt_an() {
        let (d, w) = starte(optionen(), ohne_robotik);
        warte(5, || d.status().verbunden);
        d.sende(Auftrag::Anfahren { hz: 200.0, v: 100.0, suchen: false });
        warte(5, || w.lock().unwrap().drehung != [0.0; 2]);
        d.stopp();
        assert!(ergebnis_anfahren(&d).is_err());
        assert_eq!(w.lock().unwrap().drehung, [0.0; 2]);
    }

    #[test]
    fn funkabbruch_in_der_fahrt_haelt_nach_neuverbinden_an() {
        let (d, w) = starte(optionen(), ohne_robotik);
        warte(5, || d.status().verbunden);
        d.sende(Auftrag::Anfahren { hz: 200.0, v: 100.0, suchen: false });
        warte(5, || w.lock().unwrap().drehung != [0.0; 2]);
        w.lock().unwrap().unterbrochen = true;
        warte(5, || d.status().neu_verbinden);
        assert!(w.lock().unwrap().drehung != [0.0; 2]);
        w.lock().unwrap().unterbrochen = false;
        warte(10, || d.status().verbunden);
        assert_eq!(w.lock().unwrap().drehung, [0.0; 2]);
    }

    #[test]
    fn zu_steil_wird_nicht_gefahren() {
        let (d, w) = starte(optionen(), ohne_robotik);
        assert!(anfahren(&d, 100.0, 5.0).unwrap_err().contains("steil"));
        assert!(!w.lock().unwrap().protokoll.iter().any(|z| z.contains("%R1Q,6001")));
    }

    #[test]
    fn messen_uebernimmt_die_laufende_messung() {
        let (d, w) = starte(Optionen { dauermessung: true, ..optionen() }, ohne_robotik);
        laufende_messung_anstossen(&d);
        let start = w.lock().unwrap().protokoll.iter().filter(|z| z.contains(",2008,")).count();
        let t = Instant::now();
        d.sende(Auftrag::Messen(1.5));
        let m = messung(&d).unwrap();
        assert!(t.elapsed() < Duration::from_secs(2));
        assert!((m.schraegstrecke_m.unwrap() - w.lock().unwrap().polar().2).abs() < 1e-3);
        assert_eq!(m.edm_modus_roh, Some(EDM_LAUFEND));
        assert!(m.bemerkung.contains("laufender"));
        // Keine neue Einzelmessung ausgelöst
        assert_eq!(w.lock().unwrap().protokoll.iter().filter(|z| z.contains(",2008,")).count(), start);
    }

    #[test]
    fn zusatzdaten_werden_zwischengespeichert_und_piepton_folgt_der_uebergabe() {
        let (d, w) = starte(Optionen { dauermessung: true, ..optionen() }, ohne_robotik);
        laufende_messung_anstossen(&d);
        let zaehle =|rpc: &str| w.lock().unwrap().protokoll.iter().filter(|z| z.starts_with(&format!("%R1Q,{rpc},"))).count();
        d.sende(Auftrag::Messen(1.5));
        let erste = messung(&d).unwrap();
        let atm = zaehle("2029");
        let piep = zaehle("11003");
        assert!(atm > 0 && piep > 0);
        d.sende(Auftrag::Messen(1.5));
        let zweite = messung(&d).unwrap();
        // Atmosphäre, EDM-Programm und Prismenkonstante kommen beim zweiten Mal aus dem Zwischenspeicher
        assert_eq!(zaehle("2029"), atm);
        assert_eq!(zweite.edm_modus_roh, erste.edm_modus_roh);
        assert_eq!(zweite.prismenkonstante_mm, erste.prismenkonstante_mm);
        warte(2, || zaehle("11003") > piep);
    }

    #[test]
    fn dauermessung_pausiert_und_misst_danach_wieder() {
        let (d, _) = starte(Optionen { dauermessung: true, pause_nach: Duration::from_millis(500), ..optionen() }, ohne_robotik);
        laufende_messung_anstossen(&d);
        warte(5, || d.status().live.is_none());
        d.sende(Auftrag::Messen(0.0));
        assert!(messung(&d).is_ok());
    }

    /// Erstes „Messen“ startet die laufende Streckenmessung; danach liefert sie Werte.
    fn laufende_messung_anstossen(d: &Dienst) {
        warte(5, || d.status().verbunden);
        d.sende(Auftrag::Messen(0.0));
        assert!(messung(d).is_ok());
        warte(5, || d.status().live.is_some());
    }

    #[test]
    fn speichern_uebernimmt_die_anliegende_messung_ohne_neue_messung() {
        let (d, w) = starte(Optionen { dauermessung: true, ..optionen() }, ohne_robotik);
        laufende_messung_anstossen(&d);
        let starts = || w.lock().unwrap().protokoll.iter().filter(|z| z.contains(",2008,") && z.ends_with(":1,1")).count();
        let vorher = starts();
        d.sende(Auftrag::Uebernehmen(1.5));
        let m = messung(&d).unwrap();
        assert!((m.schraegstrecke_m.unwrap() - w.lock().unwrap().polar().2).abs() < 1e-3);
        assert_eq!(m.zielhoehe_m, Some(1.5));
        assert!(m.bemerkung.contains("ohne neue Messung"));
        assert_eq!(starts(), vorher);
    }

    #[test]
    fn speichern_ohne_laufende_messung_meldet_fehler_und_misst_nicht() {
        let (d, w) = starte(optionen(), ohne_robotik);
        warte(5, || d.status().verbunden);
        // Nach einer Einzelmessung ist die Strecke gelöscht und darf nicht mit neuen Winkeln gespeichert werden
        d.sende(Auftrag::Messen(0.0));
        assert!(messung(&d).is_ok());
        let starts = || w.lock().unwrap().protokoll.iter().filter(|z| z.contains(",2008,") && z.ends_with(":1,1")).count();
        let vorher = starts();
        d.sende(Auftrag::Uebernehmen(0.0));
        let e = messung(&d).unwrap_err();
        assert!(e.contains("Messen"), "{e}");
        assert_eq!(starts(), vorher);
    }

    #[test]
    fn nach_dem_verbinden_misst_das_geraet_nicht_dauernd() {
        let (d, w) = starte(Optionen { dauermessung: true, ..optionen() }, ohne_robotik);
        warte(5, || d.status().verbunden);
        thread::sleep(Duration::from_millis(600));
        assert!(d.status().live.is_none());
        let p = w.lock().unwrap().protokoll.clone();
        // Beim Verbinden wird eine liegen gebliebene Messung beendet, aber keine neue gestartet
        assert!(p.iter().any(|z| z.contains(",2008,") && z.ends_with(":3,1")));
        assert!(!p.iter().any(|z| z.contains(",2008,") && z.ends_with(":1,1")));
    }

    #[test]
    fn lock_taste_wird_auch_im_modus_reflektorlos_uebernommen() {
        // Feldbuch auf „Reflektorlos kurz“, am Instrument wird LOCK gedrückt (Log 06.12.2026)
        let mut o = optionen();
        o.vorgabe.modus = MessModus::ReflektorlosKurz;
        let (d, w) = starte(o, |w| {
            w.lock_empfindlich = true;
            w.abgelehnt = vec![(rpc::GET_LOCK_STATUS, 27)];
        });
        warte(5, || d.status().zustand == Zustand::Ruhe);
        {
            let mut w = w.lock().unwrap();
            w.lock = true;
            w.eingerastet = true;
            w.protokoll.clear();
        }
        warte(5, || d.status().verfolgt && d.status().live.is_some());
        d.sende(Auftrag::Messen(1.5));
        assert_eq!(messung(&d).unwrap().lock_status.as_deref(), Some("LOCKED_IN"));
        let w = w.lock().unwrap();
        assert!(!w.protokoll.iter().any(|z| z.starts_with("%R1Q,17021,")), "Zieltyp umgestellt");
        assert!(w.lock && w.eingerastet, "LOCK am Instrument beendet");
    }

    #[test]
    fn reflektorlos_misst_einzeln() {
        let mut o = Optionen { dauermessung: true, ..optionen() };
        o.vorgabe.modus = MessModus::ReflektorlosKurz;
        let (d, w) = starte(o, ohne_robotik);
        warte(5, || d.status().verbunden);
        thread::sleep(Duration::from_millis(300));
        assert!(d.status().live.is_none());
        d.sende(Auftrag::Messen(0.0));
        let _ = messung(&d);
        assert!(w.lock().unwrap().protokoll.iter().any(|z| z.contains(",2008,") && z.ends_with(":1,1")));
    }

    #[test]
    fn tastentest_beobachtet_ohne_lock_zu_schalten() {
        let (d, w) = starte(optionen(), ohne_robotik);
        warte(5, || d.status().verbunden);
        w.lock().unwrap().protokoll.clear();
        d.sende(Auftrag::TastenTest { icon_laeuft: true });
        let mut t = String::new();
        warte(20, || {
            while let Some(m) = d.naechste_meldung() {
                if let Meldung::Pruefbericht(b) = m {
                    t = b;
                }
            }
            !t.is_empty()
        });
        assert!(t.contains("Phase 3") && t.contains("Bediener: ja") && !t.contains("TEST BEENDET"), "{t}");
        let w = w.lock().unwrap();
        // Höchstens das Ausschalten beim Verbinden, kein Einschalten und kein Anzielen
        assert!(!w.protokoll.iter().any(|z| z.contains("%R1Q,9") || (z.contains(",18007,") && z.ends_with(":1"))));
    }

    #[test]
    fn beenden_hinterlaesst_das_geraet_in_ruhe() {
        let (d, w) = eingerastet(optionen(), |_| {});
        drop(d);
        assert!(!w.lock().unwrap().lock);
    }

    #[test]
    fn mittel_ueber_den_nullpunkt() {
        let m = |hz| TachymeterMessung { hz_gon: Some(hz), v_gon: Some(100.0), schraegstrecke_m: Some(10.0), ..TachymeterMessung::default() };
        let erg = mittel(&[m(399.999), m(0.003)]);
        assert!((erg.hz_gon.unwrap() - 0.001).abs() < 1e-9);
    }
}
