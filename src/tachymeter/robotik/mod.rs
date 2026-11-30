// Zweck:    Zielverfolgung (ATR/LOCK) für Leica iCON iCR70: eigener Dienst-Thread mit genau einem offenen GeoCOM-Befehl,
//           Suche, Einrasten, Verfolgen, Messen, Joystick, Rohprotokoll und simuliertes Gerät (siehe Zielverfolgung.md)
// Hardware: Leica iCON iCR70 (GeoCOM über Bluetooth-SPP)
// Autor:    Johann Gerner

pub mod dienst;
pub mod leitung;
pub mod rohlog;
pub mod rpc;
pub mod simulation;
pub mod stillstand;
