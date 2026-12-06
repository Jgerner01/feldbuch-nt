// Zweck:    Rechenparameter (Fehlergrenzen, Maßstab, Gewichtung) in Freie-Stationierung.xml
// Hardware: keine
// Autor:    Johann Gerner

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::grundlagen::format::{f, parse_zahl};
use crate::grundlagen::xml_einfach::{self, XmlDokument};
use crate::grundlagen::datei_speicher;
use crate::gnss::einpassung::{EinpassMethode, GnssBezug, HoehenEinpassung};
use crate::rechnen::polar::MassstabModus;

/// Wurzelelement der Rechenparameterdatei.
const WURZEL: &str = "RechenparameterFreieStationierung";
/// Kleinster Sigma-Faktor.
const SIGMA_MIN: i32 = 1;
/// Größter Sigma-Faktor.
const SIGMA_MAX: i32 = 3;

/// Standard-Zentrierfehler am Ziel [mm].
pub const ZENTRIERFEHLER_ZIEL_STANDARD_MM: f64 = 2.0;
/// Standard-Zentrierfehler am Standpunkt [mm].
pub const ZENTRIERFEHLER_STANDPUNKT_STANDARD_MM: f64 = 0.0;
/// Vorgabe der Absteck-Toleranzen (Lage und Höhe) [mm].
pub const ABSTECK_TOLERANZ_STANDARD_MM: f64 = 10.0;

/// Vorgaben der GNSS-Messung im DXF-Viewer: Koordinatenbezug, Einpassung, Kontrollen und Absteckung.
#[derive(Clone, Debug, PartialEq)]
pub struct GnssParameter {
    pub bezug: GnssBezug,
    pub methode: EinpassMethode,
    pub hoehe: HoehenEinpassung,
    /// Ampelgrenzen der Einpassungsresiduen [cm]
    pub ampel_gruen_cm: f64,
    pub ampel_gelb_cm: f64,
    pub ampel_rot_cm: f64,
    /// Messvorgaben der T-Punkte: Epochen und Mindestdauer [s]
    pub tpunkt_epochen: usize,
    pub tpunkt_sekunden: f64,
    /// Grenzen der Kontrollpunktmessung [mm]
    pub kontrolle_lage_mm: f64,
    pub kontrolle_hoehe_mm: f64,
    /// Puffer um die T-Punkte, bevor „außerhalb der Einpassung“ gemeldet wird [%]
    pub extrapolation_prozent: f64,
    /// Epochen der Kontrollmessung bei der Absteckung
    pub absteck_epochen: usize,
    /// Mindestbewegung für die Ausrichtung der Absteckgrafik [m]
    pub ausrichtung_min_m: f64,
    /// So viele Epochen in Folge innerhalb der Toleranz, bevor die Absteckung grün zeigt
    pub stabil_epochen: usize,
    pub annaeherungston: bool,
    /// Absteckung: Klickton, der mit abnehmendem Abstand schneller wird (Toughpad, GNSS.md 12.14)
    pub annaeherung_klick: bool,
    /// Grenzen der zweiten unabhängigen Belegung: Mindestabstand [min], Lage und Höhe [mm] (GNSS.md 12.2)
    pub zweitbelegung_min: f64,
    pub zweitbelegung_lage_mm: f64,
    pub zweitbelegung_hoehe_mm: f64,
    /// Nach dem Verbinden einen Kontrollpunkt vorschlagen (GNSS.md 12.3)
    pub sitzungskontrolle: bool,
    /// UBX-Rohdaten im Projektordner GNSS mitschreiben (GNSS.md 12.6)
    pub rohdaten: bool,
    /// Linienaufnahme: Punkt alle x m bzw. alle x s (0 = aus) (GNSS.md 12.8)
    pub linie_abstand_m: f64,
    pub linie_zeit_s: f64,
    /// Elevationsmaske der Satellitenvorhersage [°] (GNSS.md 12.13)
    pub vorhersage_maske_grad: f64,
}

impl Default for GnssParameter {
    fn default() -> Self {
        Self {
            bezug: GnssBezug::Einpassung,
            methode: EinpassMethode::Helmert2D,
            hoehe: HoehenEinpassung::Verschiebung,
            ampel_gruen_cm: 1.0,
            ampel_gelb_cm: 3.0,
            ampel_rot_cm: 9.0,
            tpunkt_epochen: 30,
            tpunkt_sekunden: 60.0,
            kontrolle_lage_mm: 30.0,
            kontrolle_hoehe_mm: 50.0,
            extrapolation_prozent: 20.0,
            absteck_epochen: 5,
            ausrichtung_min_m: 2.0,
            stabil_epochen: 3,
            annaeherungston: true,
            annaeherung_klick: true,
            zweitbelegung_min: 10.0,
            zweitbelegung_lage_mm: 20.0,
            zweitbelegung_hoehe_mm: 30.0,
            sitzungskontrolle: true,
            rohdaten: false,
            linie_abstand_m: 5.0,
            linie_zeit_s: 0.0,
            vorhersage_maske_grad: 15.0,
        }
    }
}

/// Vorgaben der Zielverfolgung (Leica iCON iCR70, Zielverfolgung-Fragen.md).
#[derive(Clone, Debug, PartialEq)]
pub struct RobotikParameter {
    /// Prisma: Streckenmessung läuft ständig mit, „Messen“ übernimmt den aktuellen Wert (wie iCON build).
    pub dauermessung: bool,
    /// A-Taste (€) des Toughpad löst „Fast“ aus (anliegende Messdaten speichern) statt „Messen“.
    pub a_taste_fast: bool,
    /// ATR-Feinanzielung vor jeder Messung ohne LOCK.
    pub atr_vor_messung: bool,
    /// Vor der Messung mit LOCK auf Stillstand des Prismas warten.
    pub stillstand_warten: bool,
    pub stillstand_lage_mm: f64,
    pub stillstand_hoehe_mm: f64,
    /// Messungen je Punkt (gemittelt).
    pub anzahl: usize,
    /// Nach einem Verbindungsabbruch die Zielverfolgung wieder aufnehmen (sonst Ruhezustand).
    pub weiterverfolgen: bool,
    pub sprungwarnung: bool,
    /// Absteckung: nach der Punktwahl selbst auf die Sollrichtung fahren.
    pub anfahren_automatisch: bool,
    pub annaeherung_klick: bool,
    /// Tracking nach dieser Zeit ohne Bewegung und Bedienung anhalten [min], 0 = nie.
    pub pause_min: usize,
    /// Codes der Grenzpunkte (durch Leerzeichen, Komma oder Strichpunkt getrennt); leer = keine Warnung.
    pub grenzpunkt_codes: String,
}

impl Default for RobotikParameter {
    fn default() -> Self {
        Self {
            dauermessung: false,
            a_taste_fast: false,
            atr_vor_messung: true,
            stillstand_warten: true,
            stillstand_lage_mm: 3.0,
            stillstand_hoehe_mm: 5.0,
            anzahl: 1,
            weiterverfolgen: true,
            sprungwarnung: true,
            anfahren_automatisch: true,
            annaeherung_klick: true,
            pause_min: 5,
            grenzpunkt_codes: String::new(),
        }
    }
}

impl RobotikParameter {
    pub fn ist_grenzpunkt(&self, code: &str) -> bool {
        let code = code.trim();
        !code.is_empty() && self.grenzpunkt_codes.split([' ', ',', ';']).any(|c| !c.is_empty() && c.eq_ignore_ascii_case(code))
    }
}

/// Trennzeichen beim Schreiben von CSV-Dateien.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsvTrenner {
    /// Ein frei gewähltes Zeichen (Vorgabe `;`).
    Zeichen(char),
    Leerzeichen,
    Tab,
}

/// Namen in der Parameterdatei.
const CSV_TRENNER_LEERZEICHEN: &str = "Leerzeichen";
const CSV_TRENNER_TAB: &str = "Tab";

impl Default for CsvTrenner {
    fn default() -> Self {
        Self::Zeichen(crate::daten::csv_basis::STANDARD_TRENNER)
    }
}

impl CsvTrenner {
    /// Das zu schreibende Zeichen (ein unzulässiges eigenes Zeichen ergibt `;`).
    pub fn zeichen(self) -> char {
        match self {
            Self::Zeichen(c) if crate::daten::csv_basis::trenner_zulaessig(c) && !c.is_whitespace() => c,
            Self::Zeichen(_) => crate::daten::csv_basis::STANDARD_TRENNER,
            Self::Leerzeichen => ' ',
            Self::Tab => '\t',
        }
    }

    pub fn name(self) -> String {
        match self {
            Self::Zeichen(_) => self.zeichen().to_string(),
            Self::Leerzeichen => CSV_TRENNER_LEERZEICHEN.into(),
            Self::Tab => CSV_TRENNER_TAB.into(),
        }
    }

    pub fn aus_name(text: &str) -> Self {
        let mut zeichen = text.chars();
        match (text, zeichen.next(), zeichen.next()) {
            (t, _, _) if t.eq_ignore_ascii_case(CSV_TRENNER_TAB) => Self::Tab,
            (t, _, _) if t.eq_ignore_ascii_case(CSV_TRENNER_LEERZEICHEN) => Self::Leerzeichen,
            (_, Some(c), None) => Self::Zeichen(c),
            _ => Self::default(),
        }
    }
}

/// Papierbezogene Vorgaben für den geplanten Vektor-PDF-Export des DXF-Viewers.
#[derive(Clone, Debug, PartialEq)]
pub struct PdfParameter {
    /// Nenner des Ausgabemaßstabs 1 : n.
    pub massstab: f64,
    pub querformat: bool,
    /// Unterer Seitenrand; links 20 mm, oben und rechts 10 mm sind fest vorgegeben.
    pub rand_mm: f64,
    pub linie_min_mm: f64,
    /// Mindestdurchmesser bzw. äußere Gesamtgröße eines Punktsymbols.
    pub symbol_min_mm: f64,
}

impl Default for PdfParameter {
    fn default() -> Self {
        Self { massstab: 1000.0, querformat: false, rand_mm: 10.0, linie_min_mm: 0.25, symbol_min_mm: 2.0 }
    }
}

impl PdfParameter {
    /// Ungültige Dateieinträge ersetzen; die geforderten Papier-Mindestmaße gelten immer.
    pub fn normalisiert(&self) -> Self {
        let standard = Self::default();
        let begrenzt = |wert: f64, ersatz: f64, min: f64, max: f64| {
            if wert.is_finite() { wert.clamp(min, max) } else { ersatz }
        };
        Self {
            massstab: begrenzt(self.massstab, standard.massstab, 1.0, 1_000_000.0),
            querformat: self.querformat,
            rand_mm: begrenzt(self.rand_mm, standard.rand_mm, 0.0, 50.0),
            linie_min_mm: begrenzt(self.linie_min_mm, standard.linie_min_mm, 0.25, 10.0),
            symbol_min_mm: begrenzt(self.symbol_min_mm, standard.symbol_min_mm, 2.0, 20.0),
        }
    }
}

/// Vorgaben für den DXF-Export des DXF-Viewers (Maßstab, Symbol- und Textgröße auf dem Papier).
#[derive(Clone, Debug, PartialEq)]
pub struct DxfParameter {
    /// Nenner des Zielmaßstabs 1 : n.
    pub massstab: f64,
    /// Symbolgröße auf dem Papier [mm].
    pub symbol_mm: f64,
    /// Textgröße auf dem Papier [mm].
    pub text_mm: f64,
}

/// Grenzen des Exportmaßstabs.
pub const DXF_MASSSTAB_BEREICH: (f64, f64) = (100.0, 50_000.0);
/// Grenzen der Symbol- und Textgröße [mm].
pub const DXF_GROESSE_BEREICH_MM: (f64, f64) = (0.5, 10.0);

impl Default for DxfParameter {
    fn default() -> Self {
        Self { massstab: 1000.0, symbol_mm: 1.5, text_mm: 2.0 }
    }
}

impl DxfParameter {
    /// Ungültige Werte durch Standardwerte ersetzen, gültige in die Grenzen zwingen.
    pub fn normalisiert(&self) -> Self {
        let standard = Self::default();
        let begrenzt = |wert: f64, ersatz: f64, grenzen: (f64, f64)| {
            if wert.is_finite() { wert.clamp(grenzen.0, grenzen.1) } else { ersatz }
        };
        Self {
            massstab: begrenzt(self.massstab, standard.massstab, DXF_MASSSTAB_BEREICH).round(),
            symbol_mm: begrenzt(self.symbol_mm, standard.symbol_mm, DXF_GROESSE_BEREICH_MM),
            text_mm: begrenzt(self.text_mm, standard.text_mm, DXF_GROESSE_BEREICH_MM),
        }
    }
}

/// Rechenparameter der Stationierung und der Polarpunkte.
#[derive(Clone, Debug, PartialEq)]
pub struct Rechenparameter {
    /// Fehlergrenze für Winkelresiduen [cc].
    pub fehlergrenze_cc_winkel: f64,
    /// Fehlergrenze für Streckenresiduen [mm].
    pub fehlergrenze_mm_strecke: f64,
    /// Fehlergrenze für Höhenresiduen [mm].
    pub fehlergrenze_mm_hoehe: f64,
    /// s0-Schwellwert für die Auto-Match-Freigabe [mm].
    pub fehlergrenze_mm_s0_auto_match: f64,
    /// Freier Maßstab (true) oder Maßstab fest m=1 (false).
    pub freier_massstab: bool,
    /// 3D-Berechnung inkl. Höhen.
    pub berechnung_3d: bool,
    /// Ausgabe der Standardabweichung: 1-, 2- oder 3-fach.
    pub sigma_faktor: i32,
    pub polar_massstab_modus: MassstabModus,
    pub polar_massstab_wert: f64,
    /// Herkunft des vorgegebenen Maßstabs: "manuell" oder "UTM".
    pub polar_massstab_quelle: String,
    pub gewichtung_nahe_ziele: bool,
    pub zentrierfehler_ziel_mm: f64,
    pub zentrierfehler_standpunkt_mm: f64,
    /// Toleranzen der Absteckung im DXF-Viewer: Lage (längs und quer) und Höhe [mm].
    pub absteck_toleranz_lage_mm: f64,
    pub absteck_toleranz_hoehe_mm: f64,
    pub pdf: PdfParameter,
    pub dxf: DxfParameter,
    /// Füllfarbe (RGB) der Flächenberechnung im DXF-Viewer.
    pub flaeche_farbe: [u8; 3],
    /// Flächenprotokoll mit Grafik (Lageplan mit Punktnummern) ergänzen.
    pub flaeche_grafik_im_protokoll: bool,
    pub gnss: GnssParameter,
    pub robotik: RobotikParameter,
    /// Trennzeichen beim Schreiben von CSV-Dateien.
    pub csv_trenner: CsvTrenner,
}

/// Standardfarbe der Flächenberechnung.
pub const FLAECHE_FARBE_STANDARD: [u8; 3] = [0, 150, 200];

/// RGB als „RRGGBB".
fn farbe_hex(f: [u8; 3]) -> String {
    format!("{:02X}{:02X}{:02X}", f[0], f[1], f[2])
}

/// „RRGGBB" (auch mit führendem „#") als RGB.
fn farbe_aus_hex(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().trim_start_matches('#');
    if t.len() != 6 || !t.is_ascii() {
        return None;
    }
    let teil = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).ok();
    Some([teil(0)?, teil(2)?, teil(4)?])
}

impl Default for Rechenparameter {
    fn default() -> Self {
        Self {
            fehlergrenze_cc_winkel: 20.0,
            fehlergrenze_mm_strecke: 10.0,
            fehlergrenze_mm_hoehe: 10.0,
            fehlergrenze_mm_s0_auto_match: 20.0,
            freier_massstab: true,
            berechnung_3d: true,
            sigma_faktor: 1,
            polar_massstab_modus: MassstabModus::Eins,
            polar_massstab_wert: 1.0,
            polar_massstab_quelle: "manuell".to_string(),
            gewichtung_nahe_ziele: true,
            zentrierfehler_ziel_mm: ZENTRIERFEHLER_ZIEL_STANDARD_MM,
            zentrierfehler_standpunkt_mm: ZENTRIERFEHLER_STANDPUNKT_STANDARD_MM,
            absteck_toleranz_lage_mm: ABSTECK_TOLERANZ_STANDARD_MM,
            absteck_toleranz_hoehe_mm: ABSTECK_TOLERANZ_STANDARD_MM,
            pdf: PdfParameter::default(),
            dxf: DxfParameter::default(),
            flaeche_farbe: FLAECHE_FARBE_STANDARD,
            flaeche_grafik_im_protokoll: true,
            gnss: GnssParameter::default(),
            robotik: RobotikParameter::default(),
            csv_trenner: CsvTrenner::default(),
        }
    }
}

impl Rechenparameter {
    /// Wirksamer Sigma-Faktor (1..3).
    pub fn sigma_faktor_wirksam(&self) -> i32 {
        self.sigma_faktor.clamp(SIGMA_MIN, SIGMA_MAX)
    }

    /// Bezeichnung: "s₀", "2·s₀" oder "3·s₀".
    pub fn sigma_bez(&self) -> String {
        match self.sigma_faktor_wirksam() {
            1 => "s₀".to_string(),
            n => format!("{n}·s₀"),
        }
    }

    /// s0 [mm] mit dem eingestellten Faktor multipliziert.
    pub fn sigma_wert(&self, s0_mm: f64) -> f64 {
        s0_mm * f64::from(self.sigma_faktor_wirksam())
    }

    /// Anzeige, z. B. "2·s₀=31,2 mm".
    pub fn sigma_text(&self, s0_mm: f64, stellen: usize) -> String {
        format!(
            "{}={} mm",
            self.sigma_bez(),
            crate::grundlagen::format::de(self.sigma_wert(s0_mm), stellen)
        )
    }
}

/// Verwaltet Laden und Speichern der Rechenparameter.
pub struct RechenparameterManager {
    pfad: PathBuf,
    pub params: Rechenparameter,
}

impl RechenparameterManager {
    /// Lädt die Datei oder legt sie mit Standardwerten an.
    pub fn initialisiere(pfad: &Path) -> Self {
        let mut m = Self {
            pfad: pfad.to_path_buf(),
            params: Rechenparameter::default(),
        };
        if pfad.exists() {
            m.laden();
        } else {
            datei_speicher::laden_erfolgreich(pfad);
            let _ = m.speichern();
        }
        m
    }

    fn laden(&mut self) {
        let inhalt = match fs::read_to_string(&self.pfad) {
            Ok(t) => t,
            Err(e) => {
                datei_speicher::melde_ladefehler(&self.pfad, &e);
                self.params = Rechenparameter::default();
                return;
            }
        };
        match xml_einfach::lese(&inhalt) {
            Ok(doc) if doc.wurzel == WURZEL => {
                self.params = parse_parameter(&doc);
                datei_speicher::laden_erfolgreich(&self.pfad);
            }
            Ok(_) => self.defekt("Ungültige Rechenparameterdatei."),
            Err(fehler) => self.defekt(&fehler),
        }
    }

    fn defekt(&mut self, fehler: &str) {
        self.params = Rechenparameter::default();
        const HINWEIS: &str = "Es gelten die Standardwerte. Bitte vor dem Berechnen Fehlergrenzen, Maßstab, \
                               Gewichtung und Zentrierfehler in den Rechenparametern prüfen.";
        if let Err(e) = datei_speicher::lege_defekte_datei_beiseite(&self.pfad, &fehler, HINWEIS) {
            datei_speicher::melde_ladefehler(&self.pfad, &e);
        }
    }

    /// Macht programmweite Vorgaben (CSV-Trennzeichen) wirksam.
    pub fn wende_an(&self) {
        crate::daten::csv_basis::setze_ausgabe_trenner(self.params.csv_trenner.zeichen());
    }

    /// Speichert die Parameter.
    pub fn speichern(&self) -> io::Result<()> {
        if self.pfad.as_os_str().is_empty() {
            return Ok(());
        }
        let p = &self.params;
        let pdf = p.pdf.normalisiert();
        let dxf = p.dxf.normalisiert();
        let wahr = |b: bool| if b { "true" } else { "false" }.to_string();
        let eintraege: Vec<(&str, String)> = vec![
            ("FehlergrenzCC_Winkel", f(p.fehlergrenze_cc_winkel, 1)),
            ("FehlergrenzeMM_Strecke", f(p.fehlergrenze_mm_strecke, 1)),
            ("FehlergrenzeMM_Hoehe", f(p.fehlergrenze_mm_hoehe, 1)),
            ("FehlergrenzeMM_s0AutoMatch", f(p.fehlergrenze_mm_s0_auto_match, 1)),
            ("FreierMassstab", wahr(p.freier_massstab)),
            ("Berechnung3D", wahr(p.berechnung_3d)),
            ("SigmaFaktor", p.sigma_faktor_wirksam().to_string()),
            ("PolarMassstabModus", p.polar_massstab_modus.name().to_string()),
            ("PolarMassstabWert", f(p.polar_massstab_wert, 6)),
            ("PolarMassstabQuelle", p.polar_massstab_quelle.clone()),
            ("GewichtungNaheZiele", wahr(p.gewichtung_nahe_ziele)),
            ("ZentrierfehlerZiel_mm", f(p.zentrierfehler_ziel_mm, 1)),
            ("ZentrierfehlerStandpunkt_mm", f(p.zentrierfehler_standpunkt_mm, 1)),
            ("AbsteckToleranzLage_mm", f(p.absteck_toleranz_lage_mm, 1)),
            ("AbsteckToleranzHoehe_mm", f(p.absteck_toleranz_hoehe_mm, 1)),
            ("PdfMassstab", f(pdf.massstab, 0)),
            ("PdfQuerformat", wahr(pdf.querformat)),
            ("PdfRand_mm", f(pdf.rand_mm, 1)),
            ("PdfLinieMin_mm", f(pdf.linie_min_mm, 2)),
            ("PdfSymbolMin_mm", f(pdf.symbol_min_mm, 1)),
            ("DxfMassstab", f(dxf.massstab, 0)),
            ("DxfSymbol_mm", f(dxf.symbol_mm, 1)),
            ("DxfText_mm", f(dxf.text_mm, 1)),
            ("FlaecheFarbe", farbe_hex(p.flaeche_farbe)),
            ("FlaecheGrafikImProtokoll", wahr(p.flaeche_grafik_im_protokoll)),
            ("GnssBezug", p.gnss.bezug.name().to_string()),
            ("GnssEinpassMethode", p.gnss.methode.name().to_string()),
            ("GnssHoehenEinpassung", p.gnss.hoehe.name().to_string()),
            ("GnssAmpelGruen_cm", f(p.gnss.ampel_gruen_cm, 1)),
            ("GnssAmpelGelb_cm", f(p.gnss.ampel_gelb_cm, 1)),
            ("GnssAmpelRot_cm", f(p.gnss.ampel_rot_cm, 1)),
            ("GnssTPunktEpochen", p.gnss.tpunkt_epochen.to_string()),
            ("GnssTPunktSekunden", f(p.gnss.tpunkt_sekunden, 0)),
            ("GnssKontrolleLage_mm", f(p.gnss.kontrolle_lage_mm, 1)),
            ("GnssKontrolleHoehe_mm", f(p.gnss.kontrolle_hoehe_mm, 1)),
            ("GnssExtrapolation_Prozent", f(p.gnss.extrapolation_prozent, 0)),
            ("GnssAbsteckEpochen", p.gnss.absteck_epochen.to_string()),
            ("GnssAusrichtungMin_m", f(p.gnss.ausrichtung_min_m, 1)),
            ("GnssStabilEpochen", p.gnss.stabil_epochen.to_string()),
            ("GnssAnnaeherungston", wahr(p.gnss.annaeherungston)),
            ("GnssAnnaeherungKlick", wahr(p.gnss.annaeherung_klick)),
            ("GnssZweitbelegung_min", f(p.gnss.zweitbelegung_min, 1)),
            ("GnssZweitbelegungLage_mm", f(p.gnss.zweitbelegung_lage_mm, 1)),
            ("GnssZweitbelegungHoehe_mm", f(p.gnss.zweitbelegung_hoehe_mm, 1)),
            ("GnssSitzungskontrolle", wahr(p.gnss.sitzungskontrolle)),
            ("GnssRohdaten", wahr(p.gnss.rohdaten)),
            ("GnssLinieAbstand_m", f(p.gnss.linie_abstand_m, 2)),
            ("GnssLinieZeit_s", f(p.gnss.linie_zeit_s, 1)),
            ("GnssVorhersageMaske_Grad", f(p.gnss.vorhersage_maske_grad, 1)),
            ("RobotikDauermessung", wahr(p.robotik.dauermessung)),
            ("RobotikATasteFast", wahr(p.robotik.a_taste_fast)),
            ("RobotikAtrVorMessung", wahr(p.robotik.atr_vor_messung)),
            ("RobotikStillstandWarten", wahr(p.robotik.stillstand_warten)),
            ("RobotikStillstandLage_mm", f(p.robotik.stillstand_lage_mm, 1)),
            ("RobotikStillstandHoehe_mm", f(p.robotik.stillstand_hoehe_mm, 1)),
            ("RobotikAnzahl", p.robotik.anzahl.to_string()),
            ("RobotikWeiterverfolgen", wahr(p.robotik.weiterverfolgen)),
            ("RobotikSprungwarnung", wahr(p.robotik.sprungwarnung)),
            ("RobotikAnfahrenAutomatisch", wahr(p.robotik.anfahren_automatisch)),
            ("RobotikAnnaeherungKlick", wahr(p.robotik.annaeherung_klick)),
            ("RobotikPause_min", p.robotik.pause_min.to_string()),
            ("RobotikGrenzpunktCodes", p.robotik.grenzpunkt_codes.clone()),
            ("CsvTrennzeichen", p.csv_trenner.name()),
        ];
        datei_speicher::schreibe_text(&self.pfad, &xml_einfach::schreibe(WURZEL, &eintraege))
    }
}

fn parse_parameter(doc: &XmlDokument) -> Rechenparameter {
    let standard = Rechenparameter::default();
    let zahl = |tag: &str, ersatz: f64| doc.text(tag).and_then(parse_zahl).unwrap_or(ersatz);
    let wahrheit = |tag: &str, ersatz: bool| match doc.text(tag) {
        Some(t) => t.trim().eq_ignore_ascii_case("true"),
        None => ersatz,
    };
    Rechenparameter {
        fehlergrenze_cc_winkel: zahl("FehlergrenzCC_Winkel", standard.fehlergrenze_cc_winkel),
        fehlergrenze_mm_strecke: zahl("FehlergrenzeMM_Strecke", standard.fehlergrenze_mm_strecke),
        fehlergrenze_mm_hoehe: zahl("FehlergrenzeMM_Hoehe", standard.fehlergrenze_mm_hoehe),
        fehlergrenze_mm_s0_auto_match: zahl("FehlergrenzeMM_s0AutoMatch", standard.fehlergrenze_mm_s0_auto_match),
        freier_massstab: wahrheit("FreierMassstab", standard.freier_massstab),
        berechnung_3d: wahrheit("Berechnung3D", standard.berechnung_3d),
        sigma_faktor: zahl("SigmaFaktor", f64::from(standard.sigma_faktor)) as i32,
        polar_massstab_modus: doc
            .text("PolarMassstabModus")
            .and_then(|t| MassstabModus::aus_name(t.trim()))
            .unwrap_or(standard.polar_massstab_modus),
        polar_massstab_wert: zahl("PolarMassstabWert", standard.polar_massstab_wert),
        polar_massstab_quelle: doc
            .text("PolarMassstabQuelle")
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map_or(standard.polar_massstab_quelle, str::to_string),
        gewichtung_nahe_ziele: wahrheit("GewichtungNaheZiele", standard.gewichtung_nahe_ziele),
        zentrierfehler_ziel_mm: zahl("ZentrierfehlerZiel_mm", ZENTRIERFEHLER_ZIEL_STANDARD_MM),
        zentrierfehler_standpunkt_mm: zahl("ZentrierfehlerStandpunkt_mm", ZENTRIERFEHLER_STANDPUNKT_STANDARD_MM),
        absteck_toleranz_lage_mm: zahl("AbsteckToleranzLage_mm", ABSTECK_TOLERANZ_STANDARD_MM),
        absteck_toleranz_hoehe_mm: zahl("AbsteckToleranzHoehe_mm", ABSTECK_TOLERANZ_STANDARD_MM),
        pdf: PdfParameter {
            massstab: zahl("PdfMassstab", standard.pdf.massstab),
            querformat: wahrheit("PdfQuerformat", standard.pdf.querformat),
            rand_mm: zahl("PdfRand_mm", standard.pdf.rand_mm),
            linie_min_mm: zahl("PdfLinieMin_mm", standard.pdf.linie_min_mm),
            symbol_min_mm: zahl("PdfSymbolMin_mm", standard.pdf.symbol_min_mm),
        }.normalisiert(),
        dxf: DxfParameter {
            massstab: zahl("DxfMassstab", standard.dxf.massstab),
            symbol_mm: zahl("DxfSymbol_mm", standard.dxf.symbol_mm),
            text_mm: zahl("DxfText_mm", standard.dxf.text_mm),
        }.normalisiert(),
        flaeche_farbe: doc.text("FlaecheFarbe").and_then(farbe_aus_hex).unwrap_or(standard.flaeche_farbe),
        flaeche_grafik_im_protokoll: wahrheit("FlaecheGrafikImProtokoll", standard.flaeche_grafik_im_protokoll),
        gnss: {
            let g = GnssParameter::default();
            let ganz = |tag: &str, ersatz: usize| doc.text(tag).and_then(|t| t.trim().parse().ok()).unwrap_or(ersatz);
            GnssParameter {
                bezug: doc.text("GnssBezug").and_then(GnssBezug::aus_name).unwrap_or(g.bezug),
                methode: doc.text("GnssEinpassMethode").and_then(EinpassMethode::aus_name).unwrap_or(g.methode),
                hoehe: doc.text("GnssHoehenEinpassung").and_then(HoehenEinpassung::aus_name).unwrap_or(g.hoehe),
                ampel_gruen_cm: zahl("GnssAmpelGruen_cm", g.ampel_gruen_cm),
                ampel_gelb_cm: zahl("GnssAmpelGelb_cm", g.ampel_gelb_cm),
                ampel_rot_cm: zahl("GnssAmpelRot_cm", g.ampel_rot_cm),
                tpunkt_epochen: ganz("GnssTPunktEpochen", g.tpunkt_epochen),
                tpunkt_sekunden: zahl("GnssTPunktSekunden", g.tpunkt_sekunden),
                kontrolle_lage_mm: zahl("GnssKontrolleLage_mm", g.kontrolle_lage_mm),
                kontrolle_hoehe_mm: zahl("GnssKontrolleHoehe_mm", g.kontrolle_hoehe_mm),
                extrapolation_prozent: zahl("GnssExtrapolation_Prozent", g.extrapolation_prozent),
                absteck_epochen: ganz("GnssAbsteckEpochen", g.absteck_epochen),
                ausrichtung_min_m: zahl("GnssAusrichtungMin_m", g.ausrichtung_min_m),
                stabil_epochen: ganz("GnssStabilEpochen", g.stabil_epochen),
                annaeherungston: wahrheit("GnssAnnaeherungston", g.annaeherungston),
                annaeherung_klick: wahrheit("GnssAnnaeherungKlick", g.annaeherung_klick),
                zweitbelegung_min: zahl("GnssZweitbelegung_min", g.zweitbelegung_min),
                zweitbelegung_lage_mm: zahl("GnssZweitbelegungLage_mm", g.zweitbelegung_lage_mm),
                zweitbelegung_hoehe_mm: zahl("GnssZweitbelegungHoehe_mm", g.zweitbelegung_hoehe_mm),
                sitzungskontrolle: wahrheit("GnssSitzungskontrolle", g.sitzungskontrolle),
                rohdaten: wahrheit("GnssRohdaten", g.rohdaten),
                linie_abstand_m: zahl("GnssLinieAbstand_m", g.linie_abstand_m),
                linie_zeit_s: zahl("GnssLinieZeit_s", g.linie_zeit_s),
                vorhersage_maske_grad: zahl("GnssVorhersageMaske_Grad", g.vorhersage_maske_grad),
            }
        },
        robotik: {
            let r = RobotikParameter::default();
            let ganz = |tag: &str, ersatz: usize| doc.text(tag).and_then(|t| t.trim().parse().ok()).unwrap_or(ersatz);
            RobotikParameter {
                atr_vor_messung: wahrheit("RobotikAtrVorMessung", r.atr_vor_messung),
                stillstand_warten: wahrheit("RobotikStillstandWarten", r.stillstand_warten),
                stillstand_lage_mm: zahl("RobotikStillstandLage_mm", r.stillstand_lage_mm),
                stillstand_hoehe_mm: zahl("RobotikStillstandHoehe_mm", r.stillstand_hoehe_mm),
                anzahl: ganz("RobotikAnzahl", r.anzahl).clamp(1, 20),
                dauermessung: wahrheit("RobotikDauermessung", r.dauermessung),
                a_taste_fast: wahrheit("RobotikATasteFast", r.a_taste_fast),
                weiterverfolgen: wahrheit("RobotikWeiterverfolgen", r.weiterverfolgen),
                sprungwarnung: wahrheit("RobotikSprungwarnung", r.sprungwarnung),
                anfahren_automatisch: wahrheit("RobotikAnfahrenAutomatisch", r.anfahren_automatisch),
                annaeherung_klick: wahrheit("RobotikAnnaeherungKlick", r.annaeherung_klick),
                pause_min: ganz("RobotikPause_min", r.pause_min),
                grenzpunkt_codes: doc.text("RobotikGrenzpunktCodes").unwrap_or_default().trim().to_string(),
            }
        },
        // Nicht zuschneiden: das Trennzeichen könnte selbst ein Leerzeichen sein
        csv_trenner: doc.text("CsvTrennzeichen").map_or_else(CsvTrenner::default, CsvTrenner::aus_name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_und_sigma() {
        let dir = std::env::temp_dir().join(format!("fb-rp-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let pfad = dir.join("Freie-Stationierung.xml");
        let mut m = RechenparameterManager::initialisiere(&pfad);
        m.params.sigma_faktor = 2;
        m.params.freier_massstab = false;
        m.params.polar_massstab_modus = MassstabModus::Vorgegeben;
        m.params.polar_massstab_wert = 1.000123;
        m.params.pdf = PdfParameter { massstab: 500.0, querformat: true, rand_mm: 12.0, linie_min_mm: 0.35, symbol_min_mm: 3.0 };
        m.params.dxf = DxfParameter { massstab: 2500.0, symbol_mm: 2.5, text_mm: 3.0 };
        m.params.robotik = RobotikParameter { dauermessung: false, a_taste_fast: true, anzahl: 3, pause_min: 0, grenzpunkt_codes: "GP, 101".into(), sprungwarnung: false, ..RobotikParameter::default() };
        m.speichern().unwrap();

        let neu = RechenparameterManager::initialisiere(&pfad);
        assert_eq!(neu.params.robotik, m.params.robotik);
        assert!(neu.params.robotik.ist_grenzpunkt("gp") && neu.params.robotik.ist_grenzpunkt("101") && !neu.params.robotik.ist_grenzpunkt(""));
        assert_eq!(neu.params.sigma_faktor, 2);
        assert!(!neu.params.freier_massstab);
        assert_eq!(neu.params.polar_massstab_modus, MassstabModus::Vorgegeben);
        assert!((neu.params.polar_massstab_wert - 1.000123).abs() < 1e-9);
        assert_eq!(neu.params.sigma_bez(), "2·s₀");
        assert_eq!(neu.params.pdf, m.params.pdf);
        assert_eq!(neu.params.dxf, m.params.dxf);
        assert!((neu.params.sigma_wert(1.5) - 3.0).abs() < 1e-12);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn flaechenparameter_sind_standardmaessig_an_und_werden_gespeichert() {
        let doc = xml_einfach::lese(&format!("<{WURZEL}></{WURZEL}>")).unwrap();
        let p = parse_parameter(&doc);
        assert!(p.flaeche_grafik_im_protokoll);
        assert_eq!(p.flaeche_farbe, FLAECHE_FARBE_STANDARD);
        let doc = xml_einfach::lese(&format!("<{WURZEL}><FlaecheFarbe>#FF8000</FlaecheFarbe><FlaecheGrafikImProtokoll>false</FlaecheGrafikImProtokoll></{WURZEL}>")).unwrap();
        let p = parse_parameter(&doc);
        assert_eq!(p.flaeche_farbe, [255, 128, 0]);
        assert!(!p.flaeche_grafik_im_protokoll);
        assert_eq!(farbe_hex([255, 128, 0]), "FF8000");
        assert_eq!(farbe_aus_hex("zz"), None);
        let doc = xml_einfach::lese(&format!("<{WURZEL}><FlaecheFarbe>12</FlaecheFarbe></{WURZEL}>")).unwrap();
        assert_eq!(parse_parameter(&doc).flaeche_farbe, FLAECHE_FARBE_STANDARD);
    }

    #[test]
    fn csv_trennzeichen_wird_gespeichert_und_geprueft() {
        for t in [CsvTrenner::Zeichen('|'), CsvTrenner::Zeichen(','), CsvTrenner::Leerzeichen, CsvTrenner::Tab, CsvTrenner::default()] {
            assert_eq!(CsvTrenner::aus_name(&t.name()), t);
        }
        assert_eq!(CsvTrenner::default().zeichen(), ';');
        assert_eq!((CsvTrenner::Leerzeichen.zeichen(), CsvTrenner::Tab.zeichen()), (' ', '\t'));
        // Unzulässige eigene Zeichen ergeben den Strichpunkt
        assert_eq!(CsvTrenner::Zeichen('.').zeichen(), ';');
        assert_eq!(CsvTrenner::aus_name(""), CsvTrenner::default());
        let doc = xml_einfach::lese(&format!("<{WURZEL}></{WURZEL}>")).unwrap();
        assert_eq!(parse_parameter(&doc).csv_trenner, CsvTrenner::default());

        let dir = std::env::temp_dir().join(format!("fb-rp-csv-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let pfad = dir.join("Freie-Stationierung.xml");
        for t in [CsvTrenner::Tab, CsvTrenner::Zeichen('|')] {
            let mut m = RechenparameterManager::initialisiere(&pfad);
            m.params.csv_trenner = t;
            m.speichern().unwrap();
            assert_eq!(RechenparameterManager::initialisiere(&pfad).params.csv_trenner, t);
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn sigma_faktor_wird_begrenzt() {
        let p = Rechenparameter { sigma_faktor: 9, ..Rechenparameter::default() };
        assert_eq!(p.sigma_faktor_wirksam(), 3);
        let p = Rechenparameter { sigma_faktor: -4, ..Rechenparameter::default() };
        assert_eq!(p.sigma_faktor_wirksam(), 1);
    }

    #[test]
    fn alte_parameterdateien_erhalten_pdf_standardwerte() {
        let doc = xml_einfach::lese(&format!("<{WURZEL}><Berechnung3D>false</Berechnung3D></{WURZEL}>")).unwrap();
        let p = parse_parameter(&doc);
        assert_eq!(p.pdf, PdfParameter::default());
        assert_eq!(p.dxf, DxfParameter::default());
        assert!(!p.berechnung_3d);
    }

    #[test]
    fn pdf_parameter_halten_papier_mindestmasse_ein() {
        let doc = xml_einfach::lese(&format!("<{WURZEL}><PdfMassstab>-1</PdfMassstab><PdfLinieMin_mm>0.01</PdfLinieMin_mm><PdfSymbolMin_mm>0.5</PdfSymbolMin_mm><PdfRand_mm>200</PdfRand_mm></{WURZEL}>")).unwrap();
        let p = parse_parameter(&doc);
        assert_eq!(p.pdf.massstab, 1.0);
        assert_eq!(p.pdf.linie_min_mm, 0.25);
        assert_eq!(p.pdf.symbol_min_mm, 2.0);
        assert_eq!(p.pdf.rand_mm, 50.0);
        let p = PdfParameter { massstab: f64::NAN, linie_min_mm: f64::INFINITY, ..PdfParameter::default() }.normalisiert();
        assert_eq!(p, PdfParameter::default());
    }
}
