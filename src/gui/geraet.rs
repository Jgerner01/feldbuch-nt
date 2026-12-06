// Zweck:    Gemeinsamer Gerätezustand der Oberfläche: Verbindung (mit Zeitlimit im Hintergrund), Modell, Sprache
//           (GeoCOM/GSI Online), Parser, Messungscache, Empfangsprotokoll und Testmessung
// Hardware: Leica TS06 / TPS300 / TPS1200, Topcon, GNSS über serielle Schnittstelle (Bluetooth-SPP)
// Autor:    Johann Gerner

use std::collections::VecDeque;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use crate::daten::einstellungen::Einstellungen;
use crate::grundlagen::{kommunikationslog, protokoll};
use crate::tachymeter::anfahren::{AnfahrErgebnis, Anfahren};
use crate::tachymeter::befehle::{Befehlsgeber, DatenParser, Protokoll};
use crate::tachymeter::einrichtung::{self, Schritt, Vorgabe, Wirkung};
use crate::tachymeter::geocom;
use crate::tachymeter::gsi;
use crate::tachymeter::hilfen::{LiveWinkelSperre, MessungsCache, signal_erfolg, signal_fehler};
use crate::tachymeter::konfiguration::MessModus;
use crate::tachymeter::messablauf::{MessErgebnis, Messablauf};
use crate::tachymeter::modell::{Sprache, TachymeterModell};
use crate::tachymeter::robotik::dienst::{Auftrag, Dienst, Live, Meldung, Optionen, Status, Zustand};
use crate::tachymeter::robotik::leitung::{Leitung, Oeffner, SeriellLeitung};
use crate::tachymeter::robotik::simulation;
use crate::tachymeter::schalter::Schalter;
use crate::tachymeter::testmessung::{TestErgebnis, Testmessung};

/// Laufende Einrichtung des Geräts vor der ersten Messung einer Verbindung.
struct Einrichtung {
    schritte: VecDeque<Schritt>,
    laufend: Option<Schritt>,
    hinweise: Vec<String>,
}

/// Vorgabe nach einem bestätigten Schaltvorgang (Wechsel auf reflektorlos behält ein gewähltes RL-Programm).
fn vorgabe_nach(mut v: Vorgabe, z: SchalterZiel) -> Vorgabe {
    match z {
        SchalterZiel::Reflektorlos(false) => v.modus = MessModus::Prisma,
        SchalterZiel::Reflektorlos(true) if v.modus == MessModus::Prisma => v.modus = MessModus::ReflektorlosKurz,
        SchalterZiel::Reflektorlos(true) => {}
        SchalterZiel::Laser(an) => v.laser_an = an,
    }
    v
}

/// Was ein laufender Schaltvorgang bei Erfolg ändert.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchalterZiel {
    Reflektorlos(bool),
    Laser(bool),
}
use crate::tachymeter::verbindung::{Ereignis, SeriellEinstellung, Verbindung, hex, sichtbar};

/// Höchstzahl der Zeilen im Empfangsprotokoll.
const MAX_PROTOKOLL_ZEILEN: usize = 500;
/// Abstand der Hz-Abfragen für die Zielrichtung.
const LIVE_INTERVALL: std::time::Duration = std::time::Duration::from_millis(500);
/// Nach dieser Zeit gilt eine unbeantwortete Hz-Abfrage als verloren.
const LIVE_ANTWORT_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(crate::tachymeter::hilfen::WINKEL_ANTWORT_TIMEOUT_MS);

/// Abstand der Neigungsabfragen für die Libelle.
const NEIGUNG_INTERVALL: std::time::Duration = std::time::Duration::from_millis(400);
/// Nach dieser Zeit ohne neue Neigung gilt die Anzeige als veraltet.
const NEIGUNG_VERALTET: std::time::Duration = std::time::Duration::from_millis(3000);

/// Zustand des Messgeräts.
pub struct Geraet {
    pub verbindung: Verbindung,
    pub modell: TachymeterModell,
    pub sprache: Sprache,
    pub einstellung: SeriellEinstellung,
    pub parser: DatenParser,
    pub cache: MessungsCache,
    /// Empfangsprotokoll (neueste Zeile zuletzt).
    pub protokoll: VecDeque<String>,
    /// Gesendete und empfangene Bytes zusätzlich als Hex anzeigen.
    pub hex_anzeige: bool,
    /// Fehler eines Verbindungsversuchs; wird von der Oberfläche abgeholt und angezeigt.
    pub verbinde_fehler: Option<String>,
    /// Laufende Testmessung.
    pub test: Option<Testmessung>,
    /// Ergebnis der letzten Testmessung.
    pub test_ergebnis: Option<TestErgebnis>,
    /// Ziel ist reflektorlos (sonst Reflektor/Prisma).
    pub reflektorlos: bool,
    /// Laserpointer ist (laut letztem Schaltvorgang) an.
    pub laser_an: bool,
    /// Laufender Schaltvorgang (Reflektor/Reflektorlos oder Laserpointer).
    pub schalter: Option<Schalter>,
    /// Ergebnis des letzten Schaltvorgangs.
    pub schalter_ergebnis: Option<TestErgebnis>,
    schalter_ziel: Option<SchalterZiel>,
    /// Laufende Punktmessung.
    pub messung: Option<Messablauf>,
    /// Abgeschlossene Messung, bis der Viewer sie abholt.
    messung_ergebnis: Option<MessErgebnis>,
    /// Messung soll beginnen, sobald eine offene Hz-Abfrage beantwortet ist (Zielhöhe).
    messung_ausstehend: Option<f64>,
    /// Der Viewer möchte die Zielrichtung (laufende Hz-Abfrage) sehen.
    pub live_hz_aktiv: bool,
    /// Zuletzt gemessene Horizontalrichtung [gon].
    pub live_hz: Option<f64>,
    /// Zuletzt gemessener Vertikalwinkel [gon] (nur wenn `live_v_aktiv`, bei GeoCOM immer).
    pub live_v: Option<f64>,
    /// Zusätzlich zu Hz auch V abfragen (Messdaten-Dialog).
    pub live_v_aktiv: bool,
    live_wartet: bool,
    live_gesendet: Instant,
    live_naechste: Instant,
    /// Die Libelle ist sichtbar und möchte die Kompensatorneigung sehen.
    pub live_neigung_aktiv: bool,
    /// Zuletzt gelesene Neigung (Quer, Längs) [rad] und Zeitpunkt; `None` = Gerät liefert keine Neigung.
    neigung: Option<((f64, f64), Instant)>,
    neigung_wartet: bool,
    neigung_gesendet: Instant,
    neigung_naechste: Instant,
    /// Laufendes motorisches Anfahren.
    pub anfahren: Option<Anfahren>,
    /// Ergebnis des letzten Anfahrens, bis die Oberfläche es abholt.
    anfahren_ergebnis: Option<AnfahrErgebnis>,
    /// Gewünschter Gerätezustand (Zieltyp, Prismenkonstante, Laserpointer) aus den Einstellungen.
    vorgabe: Vorgabe,
    /// Verbindung und Vorgabe, mit denen das Gerät zuletzt eingerichtet wurde.
    eingerichtet_fuer: Option<(u32, Vorgabe)>,
    /// Laufende Einrichtung vor der ersten Messung einer Verbindung.
    einrichtung: Option<Einrichtung>,
    /// Bestätigter Schaltzustand (EDM, Laser) zum Übernehmen in die Einstellungen.
    bestaetigt: Option<SchalterZiel>,
    /// Zuletzt aus einer Antwortzeile gelesene Messung (für das Testfenster).
    pub letzte_messung: Option<crate::tachymeter::messung::TachymeterMessung>,
    /// Zähler, der bei jeder neu gelesenen Messung steigt.
    pub messung_nr: u64,
    /// Dienst des iCR70 (nur bei Geräten mit Zielverfolgung; die übrigen benutzen `verbindung`).
    dienst: Option<Dienst>,
    /// Momentaufnahme des Dienstes (einmal je Bild).
    pub robotik: Status,
    robotik_optionen: Optionen,
    /// Die laufende Messung des Dienstes ist eine Testmessung.
    robotik_test: bool,
    robotik_messung: bool,
    robotik_anfahren: bool,
    /// Bericht des ATR/LOCK-Tests, bis die Oberfläche ihn speichert.
    pub robotik_bericht: Option<String>,
    /// Aufstellung, für die vor Grenzpunkten mit 360°-Prisma schon gewarnt wurde.
    pub grenzpunkt_gewarnt: String,
    empfaenger: Receiver<Ereignis>,
}

impl Geraet {
    /// Übernimmt Modell, Sprache und Schnittstelle aus den Einstellungen (ohne zu verbinden).
    pub fn aus_einstellungen(e: &Einstellungen) -> Self {
        let verbindung = Verbindung::default();
        let empfaenger = verbindung.abonnieren();
        let sprache = Sprache::aus_name(&e.tachymeter_sprache).unwrap_or_else(|| e.tachymeter_modell.standard_sprache());
        let mut g = Self {
            verbindung,
            modell: e.tachymeter_modell,
            sprache,
            einstellung: SeriellEinstellung::aus_einstellungen(e),
            parser: DatenParser::fuer(Protokoll::Keines),
            cache: MessungsCache::default(),
            protokoll: VecDeque::new(),
            hex_anzeige: false,
            verbinde_fehler: None,
            test: None,
            test_ergebnis: None,
            reflektorlos: e.mess_modus_name != MessModus::Prisma.name(),
            laser_an: false,
            schalter: None,
            schalter_ergebnis: None,
            schalter_ziel: None,
            messung: None,
            messung_ergebnis: None,
            messung_ausstehend: None,
            live_hz_aktiv: false,
            live_hz: None,
            live_v: None,
            live_v_aktiv: false,
            live_wartet: false,
            live_gesendet: Instant::now(),
            live_naechste: Instant::now(),
            live_neigung_aktiv: false,
            neigung: None,
            neigung_wartet: false,
            neigung_gesendet: Instant::now(),
            neigung_naechste: Instant::now(),
            anfahren: None,
            anfahren_ergebnis: None,
            vorgabe: Vorgabe::aus_einstellungen(e),
            eingerichtet_fuer: None,
            einrichtung: None,
            bestaetigt: None,
            letzte_messung: None,
            messung_nr: 0,
            empfaenger,
            dienst: None,
            robotik: Status::default(),
            robotik_optionen: Optionen {
                vorgabe: Vorgabe::aus_einstellungen(e),
                dauermessung: false,
                atr_vor_messung: true,
                stillstand_warten: true,
                stillstand_lage_mm: 3.0,
                stillstand_hoehe_mm: 5.0,
                anzahl: 1,
                weiterverfolgen: true,
                sprungwarnung: true,
                pause_nach: std::time::Duration::from_secs(300),
                winkel_lesen: false,
                neigung_lesen: false,
                rohlog: None,
            },
            robotik_test: false,
            robotik_messung: false,
            robotik_anfahren: false,
            robotik_bericht: None,
            grenzpunkt_gewarnt: String::new(),
        };
        g.parser = DatenParser::fuer(g.protokoll());
        g.logge(&format!(
            "=== Programmstart: Modell {}, Sprache {}, {} ===",
            g.modell.name(),
            g.sprache.name(),
            g.einstellung.kurz()
        ));
        g
    }

    /// Schreibt eine Zeile nur in die Protokolldatei.
    fn logge(&self, zeile: &str) {
        kommunikationslog::schreibe(zeile);
    }

    /// Schaltet zwischen Reflektor und Reflektorlos um (Prisma ↔ Reflektorlos kurz).
    pub fn starte_ziel_umschaltung(&mut self) -> Result<(), String> {
        let modus = if self.reflektorlos { MessModus::Prisma } else { MessModus::ReflektorlosKurz };
        self.starte_modus_umschaltung(modus)
    }

    /// Stellt den EDM-Modus (Prisma, Reflektorlos kurz oder lang) am Gerät ein.
    pub fn starte_modus_umschaltung(&mut self, modus: MessModus) -> Result<(), String> {
        if !self.ist_verbunden() {
            return Err("Nicht verbunden – bitte zuerst verbinden.".to_string());
        }
        if self.hat_zielverfolgung() {
            return self.robotik_auftrag(Auftrag::Modus(modus));
        }
        let neu_reflektorlos = modus != MessModus::Prisma;
        let ziel_typ = i32::from(neu_reflektorlos);
        let bg = Befehlsgeber::fuer(self.protokoll());
        let befehle: Vec<(String, i32)> = bg
            .edm_modus_befehle(ziel_typ, modus.edm_programm())
            .unwrap_or_default()
            .into_iter()
            .map(|b| {
                let rpc = geocom::rpc_aus_anfrage(&b);
                (b, rpc)
            })
            .collect();
        let name = match modus {
            MessModus::Prisma => "Reflektor",
            MessModus::ReflektorlosKurz => "Reflektorlos kurz",
            MessModus::ReflektorlosLang => "Reflektorlos lang",
        };
        self.starte_schalter(
            &format!("Umschalten auf {name}"),
            befehle,
            &format!("Ziel {name} eingestellt."),
            SchalterZiel::Reflektorlos(neu_reflektorlos),
        )
    }

    /// Schaltet den Laserpointer ein oder aus.
    pub fn starte_laser_umschaltung(&mut self) -> Result<(), String> {
        if !self.ist_verbunden() {
            return Err("Nicht verbunden – bitte zuerst verbinden.".to_string());
        }
        let an = !self.laser_an;
        if self.hat_zielverfolgung() {
            return self.robotik_auftrag(Auftrag::Laser(an));
        }
        let befehle: Vec<(String, i32)> = Befehlsgeber::fuer(self.protokoll())
            .laser_befehl(an)
            .map(|b| {
                let rpc = geocom::rpc_aus_anfrage(&b);
                (b, rpc)
            })
            .into_iter()
            .collect();
        self.starte_schalter(
            if an { "Laserpointer einschalten" } else { "Laserpointer ausschalten" },
            befehle,
            if an { "Laserpointer eingeschaltet." } else { "Laserpointer ausgeschaltet." },
            SchalterZiel::Laser(an),
        )
    }

    /// Läuft gerade eine Testmessung, ein Schaltvorgang oder eine Punktmessung?
    pub fn beschaeftigt(&self) -> bool {
        self.test.is_some()
            || self.schalter.is_some()
            || self.messung.is_some()
            || self.messung_ausstehend.is_some()
            || self.anfahren.is_some()
            || self.einrichtung.is_some()
            || self.robotik_messung
            || self.dienst.as_ref().is_some_and(Dienst::beschaeftigt)
    }

    /// Startet eine Punktmessung (im Viewer). Beginnt nach einer offenen Hz-Abfrage, damit keine Antworten vermischt werden.
    pub fn starte_messung(&mut self, zielhoehe: f64) -> Result<(), String> {
        if !self.ist_verbunden() {
            return Err("Kein Tachymeter verbunden.".to_string());
        }
        if self.beschaeftigt() {
            return Err("Es läuft noch ein anderer Vorgang.".to_string());
        }
        self.messung_ergebnis = None;
        if self.hat_zielverfolgung() {
            self.robotik_test = false;
            self.robotik_messung = true;
            return self.robotik_auftrag_ungeprueft(Auftrag::Messen(zielhoehe));
        }
        self.plane_einrichtung();
        self.messung_ausstehend = Some(zielhoehe);
        Ok(())
    }

    /// „Messung speichern“: übernimmt die am Gerät anliegenden Messdaten, ohne eine Messung auszulösen
    /// (nur Geräte mit GeoCOM-Dienst, z. B. iCR70). Ohne laufende Streckenmessung meldet der Dienst einen Fehler.
    pub fn starte_uebernahme(&mut self, zielhoehe: f64) -> Result<(), String> {
        if !self.ist_verbunden() {
            return Err("Kein Tachymeter verbunden.".to_string());
        }
        if !self.hat_zielverfolgung() {
            return Err("„Messung speichern“ ist nur mit GeoCOM-Robotikgeräten möglich – bitte „Messen“ benutzen.".to_string());
        }
        if self.beschaeftigt() {
            return Err("Es läuft noch ein anderer Vorgang.".to_string());
        }
        self.messung_ergebnis = None;
        self.robotik_test = false;
        self.robotik_messung = true;
        self.robotik_auftrag_ungeprueft(Auftrag::Uebernehmen(zielhoehe))
    }

    /// Startet das motorische Anfahren der Richtung (Hz, V) in gon.
    pub fn starte_anfahren(&mut self, hz_gon: f64, v_gon: f64) -> Result<(), String> {
        self.starte_anfahren_mit(hz_gon, v_gon, false)
    }

    /// Wie `starte_anfahren`; Geräte mit Zielverfolgung suchen danach das Prisma um diese Richtung und rasten ein.
    pub fn starte_anfahren_mit(&mut self, hz_gon: f64, v_gon: f64, suchen: bool) -> Result<(), String> {
        if !self.ist_verbunden() {
            return Err("Kein Tachymeter verbunden.".to_string());
        }
        if self.beschaeftigt() {
            return Err("Es läuft noch ein anderer Vorgang.".to_string());
        }
        self.anfahren_ergebnis = None;
        if self.hat_zielverfolgung() {
            let suchen = suchen && !self.reflektorlos && self.robotik.hat_lock;
            self.robotik_anfahren = true;
            return self.robotik_auftrag_ungeprueft(Auftrag::Anfahren { hz: hz_gon, v: v_gon, suchen });
        }
        self.live_wartet = false;
        LiveWinkelSperre::anfrage_beendet();
        self.schreibe(format!("— Anfahren: Hz={hz_gon:.4} gon  V={v_gon:.4} gon —"));
        self.anfahren = Some(Anfahren::neu(self.protokoll(), hz_gon, v_gon, Instant::now()));
        Ok(())
    }

    /// Bricht das Anfahren in der Oberfläche ab (das Gerät fährt ggf. noch weiter).
    pub fn stoppe_anfahren(&mut self) {
        if self.robotik_anfahren
            && let Some(d) = &self.dienst
        {
            d.stopp();
        }
        if self.anfahren.take().is_some() {
            self.schreibe("— Anfahren abgebrochen (Gerät fährt ggf. noch) —".to_string());
        }
    }

    /// Statustext des laufenden Anfahrens.
    pub fn anfahren_status(&self) -> Option<&str> {
        if self.robotik_anfahren {
            return Some(&self.robotik.meldung);
        }
        self.anfahren.as_ref().map(Anfahren::status)
    }

    /// Holt das Ergebnis des Anfahrens ab.
    pub fn nimm_anfahr_ergebnis(&mut self) -> Option<AnfahrErgebnis> {
        self.anfahren_ergebnis.take()
    }

    /// Text zum laufenden Messvorgang für die Statuszeile.
    pub fn messung_status(&self) -> Option<&'static str> {
        if self.robotik_messung {
            Some("Messung läuft (Zielverfolgung) …")
        } else if self.einrichtung.is_some() {
            Some("Gerät wird eingestellt (Prisma, Laserpointer) …")
        } else if self.messung_ausstehend.is_some() {
            Some("Messung startet …")
        } else {
            self.messung.as_ref().map(Messablauf::status_text)
        }
    }

    /// Holt das Ergebnis einer abgeschlossenen Punktmessung ab.
    pub fn nimm_messergebnis(&mut self) -> Option<MessErgebnis> {
        self.messung_ergebnis.take()
    }

    fn starte_schalter(&mut self, beschreibung: &str, befehle: Vec<(String, i32)>, erfolg: &str, ziel: SchalterZiel) -> Result<(), String> {
        if self.beschaeftigt() {
            return Err("Es läuft noch ein anderer Vorgang.".to_string());
        }
        self.schalter_ergebnis = None;
        self.schreibe(format!("— {beschreibung} ({}) —", self.protokoll_name()));
        self.schalter = Some(Schalter::neu(beschreibung, self.protokoll(), befehle, erfolg, Instant::now()));
        self.schalter_ziel = Some(ziel);
        Ok(())
    }

    /// Das aktuell verwendete Protokoll.
    pub fn protokoll(&self) -> Protokoll {
        Protokoll::fuer(self.modell, self.sprache)
    }

    /// Schreibt Modell und Sprache in die Einstellungen (ohne zu speichern).
    pub fn in_einstellungen(&self, e: &mut Einstellungen) {
        self.einstellung.in_einstellungen(self.modell, e);
        e.tachymeter_sprache = if self.modell.sprache_waehlbar() { self.sprache.name().to_string() } else { String::new() };
    }

    /// Setzt das Modell (mit seiner Standardsprache) und passt den Parser an.
    pub fn setze_modell(&mut self, modell: TachymeterModell) {
        // Dienst und serielle Verbindung schließen sich aus
        if modell.hat_zielverfolgung() != self.hat_zielverfolgung() && (self.ist_verbunden() || self.verbindet() || self.dienst.is_some()) {
            self.trennen();
        }
        self.modell = modell;
        self.sprache = modell.standard_sprache();
        self.parser = DatenParser::fuer(self.protokoll());
    }

    /// Schaltet zwischen GeoCOM und GSI Online um.
    pub fn setze_sprache(&mut self, sprache: Sprache) {
        self.sprache = sprache;
        self.parser = DatenParser::fuer(self.protokoll());
    }

    /// Startet das Verbinden im Hintergrund (höchstens 10 s); das Ergebnis meldet `aktualisiere`.
    pub fn starte_verbinden(&mut self) -> Result<(), String> {
        let einstellung = self.einstellung.clone();
        if self.hat_zielverfolgung() {
            self.starte_dienst();
        } else {
            self.verbindung.starte_verbinden(&einstellung)?;
        }
        self.schreibe(format!(
            "Verbinde {} ({}  DTR={} RTS={}  Zeilenende={}  Modell={}  Sprache={}) …",
            einstellung.port,
            einstellung.kurz(),
            u8::from(einstellung.dtr),
            u8::from(einstellung.rts),
            einstellung.zeilenende.name(),
            self.modell.name(),
            self.sprache.name()
        ));
        Ok(())
    }

    /// Bricht einen laufenden Verbindungsversuch ab.
    pub fn abbrechen_verbinden(&mut self) {
        self.beende_dienst();
        self.verbindung.abbrechen_verbinden();
        self.schreibe("Verbindungsversuch abgebrochen.".to_string());
    }

    /// Trennt die Verbindung (ein eingeschalteter Laserpointer wird vorher ausgeschaltet).
    pub fn trennen(&mut self) {
        if self.dienst.is_some() {
            self.beende_dienst();
            self.laser_an = false;
            self.schreibe("Verbindung getrennt.".to_string());
            return;
        }
        if self.laser_an && self.ist_verbunden() {
            if let Some(b) = Befehlsgeber::fuer(self.protokoll()).laser_befehl(false) {
                let _ = self.verbindung.senden(&b);
                self.schreibe(format!(">> {b}   (Laserpointer vor dem Trennen aus)"));
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
        }
        self.laser_an = false;
        self.test = None;
        self.schalter = None;
        self.schalter_ziel = None;
        self.verbindung.trennen();
    }

    /// Sendet einen Befehl und merkt sich den RPC als Kontext für die Antwort.
    pub fn sende(&mut self, befehl: &str) -> Result<(), String> {
        if self.hat_zielverfolgung() {
            if !self.ist_verbunden() {
                return Err("Kein COM-Port verbunden.".to_string());
            }
            self.schreibe(format!(">> {befehl}"));
            return self.robotik_auftrag_ungeprueft(Auftrag::Roh(befehl.to_string()));
        }
        let rpc = geocom::rpc_aus_anfrage(befehl);
        if rpc != 0 {
            self.parser.setze_letzten_rpc(rpc);
        }
        self.verbindung.senden(befehl)?;
        self.schreibe(format!(">> {}", if befehl.is_empty() { "<Zeilenende>" } else { befehl }));
        Ok(())
    }

    /// Startet die Testmessung für das aktuelle Protokoll.
    pub fn starte_testmessung(&mut self) -> Result<(), String> {
        if !self.ist_verbunden() {
            return Err("Nicht verbunden – bitte zuerst verbinden.".to_string());
        }
        if self.beschaeftigt() {
            return Err("Es läuft noch ein anderer Vorgang.".to_string());
        }
        self.test_ergebnis = None;
        self.schreibe(format!("— Testmessung ({}) —", self.protokoll_name()));
        if self.hat_zielverfolgung() {
            self.robotik_test = true;
            self.robotik_messung = true;
            return self.robotik_auftrag_ungeprueft(Auftrag::Messen(0.0));
        }
        self.test = Some(Testmessung::neu(self.protokoll(), Instant::now()));
        Ok(())
    }

    /// Name des aktuellen Protokolls für Anzeigen.
    pub fn protokoll_name(&self) -> &'static str {
        match self.protokoll() {
            Protokoll::GeoCom => "GeoCOM",
            Protokoll::GsiOnline => "GSI Online",
            Protokoll::Topcon => "Topcon",
            Protokoll::Keines => "kein Protokoll",
        }
    }

    /// Verarbeitet Verbindungsversuch, eingegangene Ereignisse und die Testmessung (einmal je Bild aufrufen).
    pub fn aktualisiere(&mut self) {
        self.treibe_dienst();
        if self.hat_zielverfolgung() {
            return;
        }
        match self.verbindung.pruefe_verbinden() {
            Some(Ok(())) => {
                let e = self.einstellung.clone();
                self.schreibe(format!("Verbunden: {}  ({})", e.port, e.kurz()));
                protokoll::log("TACHY", &format!("Verbunden: {}  ({} Baud)", e.port, e.baud));
            }
            Some(Err(fehler)) => {
                self.schreibe(format!("Verbinden fehlgeschlagen: {fehler}"));
                self.verbinde_fehler = Some(format!(
                    "Tachymeter ({}) konnte nicht verbunden werden:\n{fehler}",
                    self.einstellung.port
                ));
            }
            None => {}
        }

        let jetzt = Instant::now();
        while let Ok(ereignis) = self.empfaenger.try_recv() {
            match ereignis {
                Ereignis::Zeile(zeile) => {
                    // Antwort auf die Hz-Abfrage der Zielrichtung: still verarbeiten (kein Protokoll-Rauschen)
                    if self.live_wartet && !self.beschaeftigt() {
                        if let Some((hz, v)) = self.live_winkel_aus(&zeile) {
                            self.live_hz = Some(hz);
                            self.live_v = v;
                            self.live_wartet = false;
                            LiveWinkelSperre::anfrage_beendet();
                            continue;
                        }
                    }
                    // Antwort auf die Neigungsabfrage der Libelle: still verarbeiten
                    if self.neigung_wartet && !self.beschaeftigt() {
                        if let Some(m) = geocom::parse_antwort(&zeile, geocom::RPC_TMC_GET_ANGLE1) {
                            self.neigung = match (m.kreuz_neigung_rad, m.laengs_neigung_rad) {
                                (Some(q), Some(l)) if m.typ != crate::tachymeter::messung::MessungsTyp::Fehler => Some(((q, l), jetzt)),
                                _ => None,
                            };
                            self.neigung_wartet = false;
                            LiveWinkelSperre::anfrage_beendet();
                            continue;
                        }
                    }
                    self.schreibe(format!("<< {zeile}"));
                    if let Some(m) = self.parser.parse_zeile(&zeile) {
                        self.schreibe(format!("   {}", m.text()));
                        self.letzte_messung = Some(m);
                        self.messung_nr += 1;
                    }
                    self.cache.verarbeite_zeile(&self.parser, &zeile);
                    if let Some(t) = self.test.as_mut() {
                        t.zeile(&zeile, jetzt);
                    }
                    if let Some(s) = self.schalter.as_mut() {
                        s.zeile(&zeile, jetzt);
                    }
                    if let Some(m) = self.messung.as_mut() {
                        m.zeile(&zeile, jetzt);
                    }
                    if let Some(a) = self.anfahren.as_mut() {
                        a.zeile(&zeile, jetzt);
                    }
                }
                Ereignis::Getrennt => {
                    self.schreibe("Verbindung getrennt.".to_string());
                    self.einrichtung = None;
                    self.eingerichtet_fuer = None;
                    self.laser_an = false;
                    self.live_wartet = false;
                    self.live_hz = None;
                    self.live_v = None;
                    self.neigung = None;
                    self.neigung_wartet = false;
                    LiveWinkelSperre::anfrage_beendet();
                    if self.messung.take().is_some() || self.messung_ausstehend.take().is_some() {
                        self.messung_ergebnis = Some(MessErgebnis::Fehler("Verbindung während der Messung getrennt.".to_string()));
                    }
                    if self.anfahren.take().is_some() {
                        self.anfahren_ergebnis = Some(AnfahrErgebnis { ok: false, text: "Verbindung während des Anfahrens getrennt.".into() });
                    }
                    if self.test.take().is_some() {
                        self.test_ergebnis = Some(TestErgebnis { ok: false, text: "Verbindung während der Testmessung getrennt.".into() });
                    }
                    if self.schalter.take().is_some() {
                        self.schalter_ziel = None;
                        self.schalter_ergebnis = Some(TestErgebnis { ok: false, text: "Verbindung während des Schaltvorgangs getrennt.".into() });
                    }
                }
                Ereignis::Bytes { gesendet, daten } => {
                    // Die Protokolldatei enthält immer die Rohbytes, die Anzeige nur auf Wunsch
                    let richtung = if gesendet { "TX" } else { "RX" };
                    let zeile = format!("{richtung} {}   |{}|", hex(&daten), sichtbar(&daten));
                    if (self.live_wartet || self.neigung_wartet) && !self.beschaeftigt() {
                        // Hz- bzw. Neigungsabfrage: nicht protokollieren
                    } else if self.hex_anzeige {
                        self.schreibe(zeile);
                    } else {
                        self.logge(&zeile);
                    }
                }
                Ereignis::Daten(_) => {}
            }
        }
        self.treibe_testmessung(jetzt);
        self.treibe_schalter(jetzt);
        self.treibe_einrichtung(jetzt);
        self.treibe_messung(jetzt);
        self.treibe_anfahren(jetzt);
        self.treibe_live(jetzt);
        self.treibe_neigung(jetzt);
    }

    /// Aktuelle Kompensatorneigung (Quer, Längs) [rad]; `None`, wenn das Gerät keine liefert oder die Werte veraltet sind.
    pub fn neigung(&self) -> Option<(f64, f64)> {
        self.neigung
            .filter(|(_, zeit)| zeit.elapsed() < NEIGUNG_VERALTET)
            .map(|(werte, _)| werte)
    }

    /// Fragt die Neigung zyklisch ab (nur GeoCOM, nur solange die Libelle sichtbar ist).
    fn treibe_neigung(&mut self, jetzt: Instant) {
        if self.neigung_wartet && jetzt.saturating_duration_since(self.neigung_gesendet) >= LIVE_ANTWORT_TIMEOUT {
            self.neigung_wartet = false;
            self.neigung = None;
            LiveWinkelSperre::anfrage_beendet();
        }
        if !self.live_neigung_aktiv || !self.ist_verbunden() || self.protokoll() != Protokoll::GeoCom {
            self.neigung = None;
            return;
        }
        if self.neigung_wartet
            || self.live_wartet
            || self.beschaeftigt()
            || LiveWinkelSperre::gesperrt()
            || jetzt < self.neigung_naechste
            || LiveWinkelSperre::antwort_offen()
        {
            return;
        }
        self.neigung_wartet = true;
        self.neigung_gesendet = jetzt;
        self.neigung_naechste = jetzt + NEIGUNG_INTERVALL;
        LiveWinkelSperre::anfrage_gesendet();
        if self.verbindung.senden(crate::tachymeter::messablauf::BEFEHL_KOMPENSATOR).is_err() {
            self.neigung_wartet = false;
            LiveWinkelSperre::anfrage_beendet();
        }
    }

    /// Sendet anstehende Befehle des Anfahrens und übernimmt das Ergebnis.
    fn treibe_anfahren(&mut self, jetzt: Instant) {
        let Some(mut a) = self.anfahren.take() else {
            return;
        };
        a.pruefe_zeit(jetzt);
        if let Some((befehl, rpc)) = a.naechster_befehl() {
            self.parser.setze_letzten_rpc(rpc);
            match self.verbindung.senden(&befehl) {
                Ok(()) => self.schreibe(format!(">> {befehl}")),
                Err(e) => {
                    self.anfahren_ergebnis = Some(AnfahrErgebnis { ok: false, text: format!("Senden fehlgeschlagen: {e}") });
                    return;
                }
            }
        }
        match a.ergebnis() {
            Some(e) => {
                self.schreibe(format!("— {} —", e.text));
                self.anfahren_ergebnis = Some(e.clone());
            }
            None => self.anfahren = Some(a),
        }
    }

    /// Horizontalrichtung aus einer Antwortzeile der Live-Abfrage.
    fn live_winkel_aus(&self, zeile: &str) -> Option<(f64, Option<f64>)> {
        let m = match self.protokoll() {
            Protokoll::GeoCom => geocom::parse_antwort(zeile, geocom::RPC_TMC_GET_ANGLE)?,
            Protokoll::GsiOnline => gsi::parse_online_zeile(zeile)?,
            _ => return None,
        };
        Some((m.hz_gon?, m.v_gon))
    }

    /// Startet eine ausstehende Messung, treibt die laufende voran und übergibt das Ergebnis.
    fn treibe_messung(&mut self, jetzt: Instant) {
        // Erst das Gerät einrichten (Zieltyp, Prismenkonstante, Laserpointer), dann messen
        if self.einrichtung.is_some() {
            return;
        }
        if let Some(zielhoehe) = self.messung_ausstehend {
            // Erst nach der Antwort auf eine offene Hz-Abfrage, damit keine Antworten vermischt werden
            if self.live_wartet && jetzt.saturating_duration_since(self.live_gesendet) < LIVE_ANTWORT_TIMEOUT {
                return;
            }
            self.live_wartet = false;
            LiveWinkelSperre::anfrage_beendet();
            self.messung_ausstehend = None;
            self.schreibe(format!("— Messung ({}) —", self.protokoll_name()));
            self.messung = Some(Messablauf::neu(self.protokoll(), zielhoehe, jetzt));
        }
        let Some(mut m) = self.messung.take() else {
            return;
        };
        m.pruefe_zeit(jetzt);
        if let Some((befehl, rpc)) = m.naechster_befehl() {
            if rpc != 0 {
                self.parser.setze_letzten_rpc(rpc);
            }
            if let Err(e) = self.verbindung.senden(&befehl) {
                self.messung_ergebnis = Some(MessErgebnis::Fehler(format!("Senden fehlgeschlagen: {e}")));
                return;
            }
            self.schreibe(format!(">> {befehl}"));
        }
        match m.ergebnis() {
            Some(e) => {
                let erfolg = matches!(e, MessErgebnis::Messung(_));
                match e {
                    MessErgebnis::Messung(g) => self.schreibe(format!("— Messung: {} —", g.text())),
                    MessErgebnis::Fehler(t) => self.schreibe(format!("— Messung fehlgeschlagen: {t} —")),
                }
                self.messung_ergebnis = Some(e.clone());
                let protokoll = self.protokoll();
                if erfolg {
                    signal_erfolg(&mut self.verbindung, protokoll);
                } else {
                    signal_fehler(&mut self.verbindung, protokoll);
                }
            }
            None => self.messung = Some(m),
        }
    }

    /// Fragt in festem Abstand die Horizontalrichtung ab, solange der Viewer die Zielrichtung zeigt.
    fn treibe_live(&mut self, jetzt: Instant) {
        if self.live_wartet && jetzt.saturating_duration_since(self.live_gesendet) >= LIVE_ANTWORT_TIMEOUT {
            self.live_wartet = false;
            LiveWinkelSperre::anfrage_beendet();
        }
        if !self.live_hz_aktiv || !self.ist_verbunden() {
            self.live_hz = None;
            self.live_v = None;
            return;
        }
        if self.live_wartet
            || self.beschaeftigt()
            || LiveWinkelSperre::gesperrt()
            || jetzt < self.live_naechste
            || LiveWinkelSperre::antwort_offen()
        {
            return;
        }
        let geber = Befehlsgeber::fuer(self.protokoll());
        let befehl = if self.live_v_aktiv { geber.winkel_befehl() } else { geber.hz_winkel_befehl() };
        let Some(befehl) = befehl else {
            return;
        };
        self.live_wartet = true;
        self.live_gesendet = jetzt;
        self.live_naechste = jetzt + LIVE_INTERVALL;
        LiveWinkelSperre::anfrage_gesendet();
        if self.verbindung.senden(&befehl).is_err() {
            self.live_wartet = false;
            LiveWinkelSperre::anfrage_beendet();
        }
    }

    /// Sendet anstehende Schaltbefehle und übernimmt das Ergebnis.
    fn treibe_schalter(&mut self, jetzt: Instant) {
        let Some(mut s) = self.schalter.take() else {
            return;
        };
        s.pruefe_zeit(jetzt);
        if let Some((befehl, rpc)) = s.naechster_befehl(jetzt) {
            if rpc != 0 {
                self.parser.setze_letzten_rpc(rpc);
            }
            match self.verbindung.senden(&befehl) {
                Ok(()) => self.schreibe(format!(">> {befehl}")),
                Err(e) => {
                    self.schalter_ergebnis = Some(TestErgebnis { ok: false, text: format!("Senden fehlgeschlagen: {e}") });
                    self.schalter_ziel = None;
                    return;
                }
            }
        }
        if let Some(e) = s.ergebnis() {
            self.schreibe(format!("— {} —", e.text));
            if e.ok {
                match self.schalter_ziel {
                    Some(SchalterZiel::Reflektorlos(rl)) => self.reflektorlos = rl,
                    Some(SchalterZiel::Laser(an)) => self.laser_an = an,
                    None => {}
                }
                if let Some(z) = self.schalter_ziel {
                    self.bestaetigt = Some(z);
                    // Ein bestätigter Schaltvorgang hält die Einrichtung aktuell (keine erneute Einrichtung nötig)
                    if let Some((_, v)) = self.eingerichtet_fuer.as_mut() {
                        *v = vorgabe_nach(*v, z);
                    }
                }
            }
            self.schalter_ergebnis = Some(e.clone());
            self.schalter_ziel = None;
        } else {
            self.schalter = Some(s);
        }
    }

    /// Sendet anstehende Befehle der Testmessung und beendet sie bei Ergebnis oder Zeitablauf.
    fn treibe_testmessung(&mut self, jetzt: Instant) {
        let Some(mut test) = self.test.take() else {
            return;
        };
        test.pruefe_zeit(jetzt);
        if let Some((befehl, rpc)) = test.naechster_befehl() {
            self.parser.setze_letzten_rpc(rpc);
            match self.verbindung.senden(&befehl) {
                Ok(()) => self.schreibe(format!(">> {}", if befehl.is_empty() { "<Zeilenende>" } else { &befehl })),
                Err(e) => {
                    self.test_ergebnis = Some(TestErgebnis { ok: false, text: format!("Senden fehlgeschlagen: {e}") });
                    return;
                }
            }
        }
        if let Some(e) = test.ergebnis() {
            self.schreibe(format!("— {} —", e.text));
            self.test_ergebnis = Some(e.clone());
        } else {
            self.test = Some(test);
        }
    }

    /// Übernimmt den gewünschten Gerätezustand aus den Einstellungen (jedes Bild). Eine Änderung führt vor der
    /// nächsten Messung zu einer erneuten Einrichtung.
    pub fn setze_vorgabe(&mut self, v: Vorgabe) {
        self.vorgabe = v;
    }

    /// Bestätigter Schaltzustand (EDM, Laser) zum Speichern in den Einstellungen.
    pub fn nimm_bestaetigung(&mut self) -> Option<SchalterZiel> {
        self.bestaetigt.take()
    }

    /// Ist das Gerät auf dieser Verbindung mit der aktuellen Vorgabe eingerichtet?
    pub fn ist_eingerichtet(&self) -> bool {
        self.eingerichtet_fuer == Some((self.verbindung.verbindungs_nr(), self.vorgabe))
    }

    /// Plant vor einer Messung die Einrichtung, wenn das Gerät auf dieser Verbindung noch nicht (oder mit anderer
    /// Vorgabe) eingerichtet wurde – nach Neustart, Neuverbindung oder geänderter Einstellung.
    fn plane_einrichtung(&mut self) {
        if self.ist_eingerichtet() {
            return;
        }
        let (schritte, hinweise) = einrichtung::schritte(self.protokoll(), &self.vorgabe);
        if schritte.is_empty() {
            self.eingerichtet_fuer = Some((self.verbindung.verbindungs_nr(), self.vorgabe));
            return;
        }
        self.schreibe(format!("— Gerät vor der ersten Messung einstellen: {} —", self.vorgabe.text()));
        self.einrichtung = Some(Einrichtung { schritte: schritte.into(), laufend: None, hinweise });
    }

    /// Führt die Einrichtung Schritt für Schritt aus (je Schritt ein Schaltvorgang mit Quittung). Scheitert ein
    /// kritischer Schritt (Zieltyp, Prismenkonstante), wird die ausstehende Messung mit Fehler beendet.
    fn treibe_einrichtung(&mut self, jetzt: Instant) {
        let Some(mut e) = self.einrichtung.take() else {
            return;
        };
        if self.schalter.is_some() {
            self.einrichtung = Some(e);
            return;
        }
        if let Some(schritt) = e.laufend.take() {
            match self.schalter_ergebnis.take() {
                Some(r) if r.ok => {}
                Some(r) if schritt.kritisch => {
                    let text = format!("Gerät konnte vor der Messung nicht eingestellt werden ({}): {}", schritt.beschreibung, r.text);
                    self.schreibe(format!("— {text} —"));
                    protokoll::log("TACHY", &text);
                    crate::daten::messprotokoll::protokolliere_aktiv(
                        crate::daten::messprotokoll::Eintrag::neu(crate::daten::messprotokoll::Ereignis::Geraet).quelle(crate::daten::messprotokoll::QUELLE_PROGRAMM).text(text.clone()),
                    );
                    if self.messung_ausstehend.take().is_some() {
                        self.messung_ergebnis = Some(MessErgebnis::Fehler(text));
                    }
                    return;
                }
                Some(r) => e.hinweise.push(r.text.clone()),
                None => {}
            }
        }
        // Eine offene Hz-Abfrage zuerst beantworten lassen, damit keine Antworten vermischt werden
        if self.live_wartet && jetzt.saturating_duration_since(self.live_gesendet) < LIVE_ANTWORT_TIMEOUT {
            self.einrichtung = Some(e);
            return;
        }
        self.live_wartet = false;
        LiveWinkelSperre::anfrage_beendet();
        match e.schritte.pop_front() {
            Some(s) => {
                self.schalter_ergebnis = None;
                self.schreibe(format!("— Einrichtung: {} —", s.beschreibung));
                self.schalter = Some(Schalter::neu(&s.beschreibung, self.protokoll(), s.befehle.clone(), &format!("{} eingestellt.", s.beschreibung), jetzt));
                self.schalter_ziel = match s.wirkung {
                    Wirkung::Reflektorlos(rl) => Some(SchalterZiel::Reflektorlos(rl)),
                    Wirkung::Laser(an) => Some(SchalterZiel::Laser(an)),
                    Wirkung::Keine => None,
                };
                e.laufend = Some(s);
                self.einrichtung = Some(e);
            }
            None => {
                self.eingerichtet_fuer = Some((self.verbindung.verbindungs_nr(), self.vorgabe));
                let mut text = format!("Gerät vor der ersten Messung eingestellt: {}", self.vorgabe.text());
                if !e.hinweise.is_empty() {
                    text.push_str(&format!(" – Hinweis: {}", e.hinweise.join("; ")));
                }
                self.schreibe(format!("— {text} —"));
                protokoll::log("TACHY", &text);
                crate::daten::messprotokoll::protokolliere_aktiv(
                    crate::daten::messprotokoll::Eintrag::neu(crate::daten::messprotokoll::Ereignis::Geraet).quelle(crate::daten::messprotokoll::QUELLE_PROGRAMM).text(text),
                );
            }
        }
    }

    /// Schreibt eine Zeile ins Empfangsprotokoll der Oberfläche und in die Protokolldatei.
    fn schreibe(&mut self, zeile: String) {
        self.logge(&zeile);
        if self.protokoll.len() >= MAX_PROTOKOLL_ZEILEN {
            self.protokoll.pop_front();
        }
        self.protokoll.push_back(zeile);
    }

    /// Ist die Verbindung offen?
    pub fn ist_verbunden(&self) -> bool {
        if self.hat_zielverfolgung() { self.dienst.is_some() && self.robotik.verbunden } else { self.verbindung.ist_verbunden() }
    }

    /// Wird gerade verbunden?
    pub fn verbindet(&self) -> bool {
        if self.hat_zielverfolgung() { self.dienst.is_some() && !self.robotik.verbunden } else { self.verbindung.verbindet() }
    }

    // ── Zielverfolgung (iCR70) ───────────────────────────────────────────────

    pub fn hat_zielverfolgung(&self) -> bool {
        self.modell.hat_zielverfolgung()
    }

    /// Läuft gerade die Dienstverbindung (auch im Aufbau)?
    pub fn dienst_laeuft(&self) -> bool {
        self.dienst.is_some()
    }

    fn starte_dienst(&mut self) {
        self.beende_dienst();
        let e = self.einstellung.clone();
        let welt = simulation::GeteilteWelt::default();
        let simuliert = simulation::eingeschaltet();
        if let Ok(mut w) = welt.lock() {
            w.bewegt = true;
        }
        let oeffner: Oeffner = Box::new(move || {
            if simuliert {
                return Ok(Box::new(simulation::SimLeitung::neu(std::sync::Arc::clone(&welt))) as Box<dyn Leitung>);
            }
            SeriellLeitung::oeffne(&e).map(|l| Box::new(l) as Box<dyn Leitung>)
        });
        let d = Dienst::starte(oeffner, self.robotik_optionen.clone());
        self.robotik = d.status();
        self.dienst = Some(d);
    }

    fn beende_dienst(&mut self) {
        self.dienst = None;
        self.robotik = Status::default();
        self.robotik_abgebrochen("Verbindung getrennt.");
        self.live_hz = None;
        self.live_v = None;
        self.neigung = None;
    }

    /// Laufende Vorgänge des Dienstes mit Fehler beenden.
    fn robotik_abgebrochen(&mut self, text: &str) {
        if std::mem::take(&mut self.robotik_messung) {
            self.robotik_messfehler(text.to_string());
        }
        if std::mem::take(&mut self.robotik_anfahren) {
            self.anfahren_ergebnis = Some(AnfahrErgebnis { ok: false, text: text.to_string() });
        }
    }

    fn robotik_messfehler(&mut self, text: String) {
        self.schreibe(format!("— Messung fehlgeschlagen: {text} —"));
        if std::mem::take(&mut self.robotik_test) {
            self.test_ergebnis = Some(TestErgebnis { ok: false, text });
        } else {
            self.messung_ergebnis = Some(MessErgebnis::Fehler(text));
        }
    }

    fn robotik_auftrag_ungeprueft(&mut self, a: Auftrag) -> Result<(), String> {
        match &self.dienst {
            Some(d) => {
                d.sende(a);
                Ok(())
            }
            None => Err("Kein Tachymeter verbunden.".to_string()),
        }
    }

    /// Auftrag an den Dienst, wenn kein anderer Vorgang läuft.
    pub fn robotik_auftrag(&mut self, a: Auftrag) -> Result<(), String> {
        if !self.ist_verbunden() {
            return Err("Kein Tachymeter verbunden.".to_string());
        }
        if self.beschaeftigt() {
            return Err("Es läuft noch ein anderer Vorgang.".to_string());
        }
        self.robotik_auftrag_ungeprueft(a)
    }

    /// Hält Suche, Fahrt und Verfolgung an.
    pub fn robotik_stopp(&self) {
        if let Some(d) = &self.dienst {
            d.stopp();
        }
    }

    pub fn robotik_joystick(&self, hz: f64, v: f64) {
        if let Some(d) = &self.dienst {
            d.joystick(hz, v);
        }
    }

    pub fn robotik_warnung_gelesen(&mut self) {
        self.robotik.warnung = None;
        if let Some(d) = &self.dienst {
            d.warnung_gelesen();
        }
    }

    /// Laufender Messwert der Zielverfolgung, solange er frisch ist.
    pub fn robotik_live(&self) -> Option<&Live> {
        self.robotik.live.as_ref().filter(|l| l.zeit.elapsed() < NEIGUNG_VERALTET / 2)
    }

    /// Übernimmt die Vorgaben der Zielverfolgung aus den Rechenparametern (jedes Bild).
    pub fn setze_robotik(&mut self, r: &crate::daten::rechenparameter::RobotikParameter, rohlog: Option<std::path::PathBuf>) {
        let o = &mut self.robotik_optionen;
        o.vorgabe = self.vorgabe;
        o.dauermessung = r.dauermessung;
        o.atr_vor_messung = r.atr_vor_messung;
        o.stillstand_warten = r.stillstand_warten;
        o.stillstand_lage_mm = r.stillstand_lage_mm;
        o.stillstand_hoehe_mm = r.stillstand_hoehe_mm;
        o.anzahl = r.anzahl;
        o.weiterverfolgen = r.weiterverfolgen;
        o.sprungwarnung = r.sprungwarnung;
        o.pause_nach = std::time::Duration::from_secs(r.pause_min as u64 * 60);
        o.winkel_lesen = self.live_hz_aktiv;
        o.neigung_lesen = self.live_neigung_aktiv;
        o.rohlog = rohlog;
        if let Some(d) = &self.dienst {
            let neu = self.robotik_optionen.clone();
            d.aendere_optionen(|x| *x = neu);
        }
    }

    /// Holt Zustand und Meldungen des Dienstes (einmal je Bild).
    fn treibe_dienst(&mut self) {
        let Some(d) = &self.dienst else {
            return;
        };
        let mut meldungen = Vec::new();
        while let Some(m) = d.naechste_meldung() {
            meldungen.push(m);
        }
        self.robotik = d.status();
        self.live_hz = self.robotik.winkel.map(|w| w.0).filter(|_| self.live_hz_aktiv);
        self.live_v = self.robotik.winkel.map(|w| w.1).filter(|_| self.live_hz_aktiv);
        self.neigung = self.robotik.neigung;
        for m in meldungen {
            self.verarbeite_meldung(m);
        }
        if self.dienst.is_some() && self.robotik.zustand == Zustand::Getrennt {
            self.beende_dienst();
        }
    }

    fn verarbeite_meldung(&mut self, m: Meldung) {
        use crate::daten::messprotokoll::{Eintrag, Ereignis as Art, QUELLE_PROGRAMM, protokolliere_aktiv};
        match m {
            Meldung::Verbunden(t) => {
                self.schreibe(format!("Verbunden: {t}"));
                protokoll::log("TACHY", &format!("Verbunden: {t}"));
                protokolliere_aktiv(Eintrag::neu(Art::Geraet).quelle(QUELLE_PROGRAMM).text(format!("Gerät: {t}")));
            }
            Meldung::VerbindenFehler(t) => {
                self.schreibe(format!("Verbinden fehlgeschlagen: {t}"));
                self.verbinde_fehler = Some(format!("Tachymeter ({}) konnte nicht verbunden werden:\n{t}", self.einstellung.port));
            }
            Meldung::Getrennt => {
                self.laser_an = false;
                self.robotik_abgebrochen("Verbindung unterbrochen.");
                crate::grundlagen::ton::fehler();
            }
            Meldung::Zeile(z) => self.schreibe(z),
            Meldung::RohAntwort(rpc, z) => {
                self.schreibe(format!("<< {z}"));
                self.parser.setze_letzten_rpc(rpc);
                if let Some(m) = self.parser.parse_zeile(&z) {
                    self.schreibe(format!("   {}", m.text()));
                    self.letzte_messung = Some(m);
                    self.messung_nr += 1;
                }
                self.cache.verarbeite_zeile(&self.parser, &z);
            }
            Meldung::Messung(r) => {
                self.robotik_messung = false;
                match *r {
                    Ok(mut m) => {
                        if simulation::eingeschaltet() {
                            m.quelle = "SIMULATION".to_string();
                        }
                        self.schreibe(format!("— Messung: {} —", m.text()));
                        if std::mem::take(&mut self.robotik_test) {
                            self.test_ergebnis = Some(TestErgebnis { ok: true, text: m.text() });
                        } else {
                            self.messung_ergebnis = Some(MessErgebnis::Messung(Box::new(m)));
                        }
                    }
                    Err(t) => self.robotik_messfehler(t),
                }
            }
            Meldung::Anfahren(r) => {
                self.robotik_anfahren = false;
                let (ok, text) = r.map_or_else(|e| (false, e), |t| (true, t));
                self.anfahren_ergebnis = Some(AnfahrErgebnis { ok, text });
            }
            Meldung::Modus(r) => {
                let (ok, text) = match r {
                    Ok(m) => {
                        self.reflektorlos = m != MessModus::Prisma;
                        self.bestaetigt = Some(SchalterZiel::Reflektorlos(self.reflektorlos));
                        self.vorgabe.modus = m;
                        (true, format!("Ziel {} eingestellt.", m.name()))
                    }
                    Err(t) => (false, t),
                };
                self.schreibe(format!("— {text} —"));
                self.schalter_ergebnis = Some(TestErgebnis { ok, text });
            }
            Meldung::Laser(r) => {
                let (ok, text) = match r {
                    Ok(an) => {
                        self.laser_an = an;
                        self.bestaetigt = Some(SchalterZiel::Laser(an));
                        (true, format!("Laserpointer {}", if an { "eingeschaltet." } else { "ausgeschaltet." }))
                    }
                    Err(t) => (false, t),
                };
                self.schalter_ergebnis = Some(TestErgebnis { ok, text });
            }
            Meldung::ZielVerloren => crate::grundlagen::ton::fehler(),
            Meldung::Pruefbericht(b) => {
                // auch im Protokollfenster zeigen (und damit im Kommunikationsprotokoll)
                for z in b.lines().filter(|z| !z.trim().is_empty()) {
                    self.schreibe(z.to_string());
                }
                self.robotik_bericht = Some(b);
            }
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn neues_geraet() -> Geraet {
        let e = Einstellungen::mit_pfad(std::env::temp_dir().join("fb-geraet-test.xml"));
        Geraet::aus_einstellungen(&e)
    }

    #[test]
    fn einrichtung_folgt_vorgabe_und_verbindung() {
        let mut g = neues_geraet();
        // Ohne Verbindung ist nichts eingerichtet; die Vorgabe kommt aus den Einstellungen
        assert!(!g.ist_eingerichtet());
        let v = Vorgabe { modus: MessModus::Prisma, prismenkonstante_mm: -17.5, laser_an: true };
        g.setze_vorgabe(v);
        g.eingerichtet_fuer = Some((g.verbindung.verbindungs_nr(), v));
        assert!(g.ist_eingerichtet());
        // Geänderte Einstellung (z. B. anderes Prisma) → vor der nächsten Messung erneut einrichten
        g.setze_vorgabe(Vorgabe { prismenkonstante_mm: 0.0, ..v });
        assert!(!g.ist_eingerichtet());
        // Bestätigte Schaltvorgänge führen die Vorgabe nach
        let rl = vorgabe_nach(v, SchalterZiel::Reflektorlos(true));
        assert_eq!(rl.modus, MessModus::ReflektorlosKurz);
        assert_eq!(vorgabe_nach(Vorgabe { modus: MessModus::ReflektorlosLang, ..v }, SchalterZiel::Reflektorlos(true)).modus, MessModus::ReflektorlosLang);
        assert_eq!(vorgabe_nach(rl, SchalterZiel::Reflektorlos(false)).modus, MessModus::Prisma);
        assert!(!vorgabe_nach(v, SchalterZiel::Laser(false)).laser_an);
        // Ohne Verbindung startet keine Messung und damit auch keine Einrichtung
        assert!(g.starte_messung(1.5).is_err());
        assert!(g.einrichtung.is_none());
    }

    #[test]
    fn protokoll_ist_begrenzt_und_sendefehler_wird_gemeldet() {
        let mut g = neues_geraet();
        for i in 0..(MAX_PROTOKOLL_ZEILEN + 20) {
            g.schreibe(format!("z{i}"));
        }
        assert_eq!(g.protokoll.len(), MAX_PROTOKOLL_ZEILEN);
        assert_eq!(g.protokoll.back().map(String::as_str), Some("z519"));
        assert!(g.sende("%R1Q,2108,0:5000,1").is_err());
        assert_eq!(g.parser.letzter_rpc, 2108);
        assert!(!g.ist_verbunden());
    }

    #[test]
    fn sprache_wechselt_protokoll_und_parser() {
        let mut g = neues_geraet();
        g.setze_modell(TachymeterModell::LeicaTps300);
        assert_eq!(g.protokoll(), Protokoll::GsiOnline);
        assert_eq!(g.parser.format_name(), "GSI-Online");
        g.setze_sprache(Sprache::GeoCom);
        assert_eq!(g.protokoll(), Protokoll::GeoCom);
        assert_eq!(g.parser.format_name(), "GeoCOM");
        g.setze_modell(TachymeterModell::LeicaTs06);
        assert_eq!(g.sprache, Sprache::GeoCom);
    }

    #[test]
    fn sprache_wird_gespeichert_und_gelesen() {
        let mut e = Einstellungen::mit_pfad(std::env::temp_dir().join("fb-geraet-test2.xml"));
        let mut g = neues_geraet();
        g.setze_modell(TachymeterModell::LeicaTs06);
        g.setze_sprache(Sprache::GsiOnline);
        g.in_einstellungen(&mut e);
        assert_eq!(e.tachymeter_sprache, "GSI Online");
        let g2 = Geraet::aus_einstellungen(&e);
        assert_eq!(g2.sprache, Sprache::GsiOnline);
        // Bei Geräten ohne Sprachwahl wird nichts gespeichert
        let mut g3 = neues_geraet();
        g3.setze_modell(TachymeterModell::TopconGts);
        g3.in_einstellungen(&mut e);
        assert!(e.tachymeter_sprache.is_empty());
    }

    #[test]
    fn testmessung_braucht_verbindung() {
        let mut g = neues_geraet();
        assert!(g.starte_testmessung().is_err());
        assert!(g.test.is_none());
    }
}
