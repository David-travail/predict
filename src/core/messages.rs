//! Rédaction des alertes : ligne de lecture et piste d'action selon la famille de la paire.
//!
//! Usage visé : pendant une baisse, passer des altcoins au BTC, puis du BTC vers un stablecoin
//! en euros (EURC) ou de l'or tokenisé (PAXG), et revenir à la reprise.

use crate::core::detection::SignalDetection;
use crate::core::modeles::{DirectionAlerte, TypePaire};
use crate::core::niveaux::NiveauAlerte;
use crate::data::kraken::decouper_symbole;

/// Actif de base d'une paire (ex. `ETH` pour `ETHBTC`, `PAXG` pour `PAXGEUR`).
fn base(symbole: &str) -> String {
    decouper_symbole(symbole).map_or_else(|| symbole.to_uppercase(), |(b, _)| b)
}

/// Ligne de lecture simple d'une alerte de paire.
///
/// Entrées : symbole, famille et sens.
/// Sortie : phrase courte (ex. « ETH faiblit face au BTC »).
pub fn lecture(symbole: &str, famille: TypePaire, sens: DirectionAlerte) -> String {
    let actif = base(symbole);
    let contre_btc = symbole.to_uppercase().ends_with("BTC");
    match (famille, sens) {
        (TypePaire::Rotation, DirectionAlerte::Baisse) => format!("{actif} faiblit face au BTC"),
        (TypePaire::Rotation, DirectionAlerte::Hausse) => {
            format!("{actif} reprend le dessus sur le BTC")
        }
        (TypePaire::Refuge, DirectionAlerte::Hausse) if contre_btc => {
            "L'or prend le dessus sur le BTC".into()
        }
        (TypePaire::Refuge, DirectionAlerte::Baisse) if contre_btc => {
            "Le BTC reprend le dessus sur l'or".into()
        }
        (TypePaire::Refuge, DirectionAlerte::Hausse) => "L'or monte en euros".into(),
        (TypePaire::Refuge, DirectionAlerte::Baisse) => "L'or baisse en euros".into(),
        (TypePaire::Exposition, _) => format!("{actif} bascule à la {}", sens.libelle()),
    }
}

/// Piste d'action correspondant à une alerte de paire.
///
/// Entrées : symbole, famille, niveau et sens.
/// Sortie : phrase indiquant quand basculer et vers quoi.
pub fn piste(
    symbole: &str,
    famille: TypePaire,
    niveau: NiveauAlerte,
    sens: DirectionAlerte,
) -> String {
    let actif = base(symbole);
    let confirme = niveau == NiveauAlerte::Confirme;
    let contre_btc = symbole.to_uppercase().ends_with("BTC");
    match (famille, sens) {
        (TypePaire::Rotation, DirectionAlerte::Baisse) => {
            format!("Moment logique pour passer de {actif} au BTC.")
        }
        (TypePaire::Rotation, DirectionAlerte::Hausse) => {
            format!("Moment logique pour revenir du BTC vers {actif}.")
        }
        (TypePaire::Refuge, DirectionAlerte::Hausse) if contre_btc => {
            "Moment logique pour passer du BTC à PAXG.".into()
        }
        (TypePaire::Refuge, DirectionAlerte::Baisse) if contre_btc => {
            "Moment logique pour revenir de PAXG vers le BTC.".into()
        }
        (TypePaire::Refuge, _) => "Indication sur l'or en euros, à lire avec PAXGBTC.".into(),
        (TypePaire::Exposition, DirectionAlerte::Baisse) if confirme => {
            "Tendance changée (tardif mais fiable) : le reste passe à l'abri (EURC ou PAXG).".into()
        }
        (TypePaire::Exposition, DirectionAlerte::Baisse) => {
            "Retournement probable mais pas acquis.".into()
        }
        (TypePaire::Exposition, DirectionAlerte::Hausse) if confirme => {
            "Signal pour revenir de l'EURC ou de PAXG vers la crypto.".into()
        }
        (TypePaire::Exposition, DirectionAlerte::Hausse) => {
            "Reprise possible, pas encore acquise.".into()
        }
    }
}

/// Données d'une alerte de paire à notifier.
pub struct AlertePaire<'a> {
    pub symbole: &'a str,
    pub famille: TypePaire,
    pub niveau: NiveauAlerte,
    pub sens: DirectionAlerte,
    pub unite: &'a str,
    pub prix: f64,
    pub signaux: &'a [SignalDetection],
    pub rsi: Option<f64>,
    pub horodatage: &'a str,
}

/// Message Telegram d'une alerte de paire.
pub fn message_paire(a: &AlertePaire) -> String {
    let signaux: Vec<&str> = a
        .signaux
        .iter()
        .filter(|s| s.direction == a.sens)
        .map(|s| s.signal.libelle())
        .collect();
    let mut lignes = vec![
        format!(
            "{} {} — {}",
            a.niveau.icone(Some(a.sens)),
            a.niveau.libelle(Some(a.sens)),
            a.symbole
        ),
        format!("Famille : {} · Période : {}", a.famille.libelle(), a.unite),
        format!("Lecture : {}", lecture(a.symbole, a.famille, a.sens)),
        format!("Prix : {}", formater_prix(a.prix)),
    ];
    if a.niveau == NiveauAlerte::Confirme {
        lignes.push("Confirmation : EMA, Supertrend, ADX et volume réunis".into());
    } else if !signaux.is_empty() {
        lignes.push(format!("Signaux : {}", signaux.join(", ")));
    }
    if let Some(rsi) = a.rsi {
        lignes.push(format!("RSI : {rsi:.1}"));
    }
    lignes.push(format!(
        "Piste : {}",
        piste(a.symbole, a.famille, a.niveau, a.sens)
    ));
    lignes.push(format!("Heure : {}", a.horodatage));
    lignes.join("\n")
}

/// Message Telegram de la vigilance générale.
///
/// Entrées : sens, paires en alerte dans ce sens et horodatage.
pub fn message_generale(sens: DirectionAlerte, paires: &[String], horodatage: &str) -> String {
    let piste = match sens {
        DirectionAlerte::Baisse => {
            "Moment logique pour mettre une première partie à l'abri (EURC ou PAXG)."
        }
        DirectionAlerte::Hausse => "Signal pour commencer à revenir vers la crypto.",
    };
    format!(
        "🟠 Vigilance générale {}\nLecture : Le marché bascule à la {}\nPaires en alerte : {}\nPiste : {piste}\nHeure : {horodatage}",
        sens.libelle(),
        sens.libelle(),
        paires.join(", ")
    )
}

/// Prix lisible : 2 décimales au-dessus de 1, 8 chiffres significatifs en dessous.
fn formater_prix(prix: f64) -> String {
    if prix.abs() >= 1.0 {
        format!("{prix:.2}")
    } else {
        format!("{prix:.8}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::detection::SignalPrecoce;

    #[test]
    fn lectures_par_famille() {
        assert_eq!(
            lecture("ETHBTC", TypePaire::Rotation, DirectionAlerte::Baisse),
            "ETH faiblit face au BTC"
        );
        assert_eq!(
            lecture("PAXGBTC", TypePaire::Refuge, DirectionAlerte::Hausse),
            "L'or prend le dessus sur le BTC"
        );
        assert_eq!(
            lecture("BTCEUR", TypePaire::Exposition, DirectionAlerte::Baisse),
            "BTC bascule à la baisse"
        );
        assert!(
            piste(
                "SOLBTC",
                TypePaire::Rotation,
                NiveauAlerte::Vigilance,
                DirectionAlerte::Baisse
            )
            .contains("de SOL au BTC")
        );
        assert!(
            piste(
                "PAXGBTC",
                TypePaire::Refuge,
                NiveauAlerte::Vigilance,
                DirectionAlerte::Hausse
            )
            .contains("du BTC à PAXG")
        );
    }

    #[test]
    fn message_complet() {
        let signaux = [
            SignalDetection {
                signal: SignalPrecoce::EcartExtreme,
                direction: DirectionAlerte::Baisse,
            },
            SignalDetection {
                signal: SignalPrecoce::Divergence,
                direction: DirectionAlerte::Hausse,
            },
        ];
        let m = message_paire(&AlertePaire {
            symbole: "ETHEUR",
            famille: TypePaire::Exposition,
            niveau: NiveauAlerte::Vigilance,
            sens: DirectionAlerte::Baisse,
            unite: "1d",
            prix: 2345.678,
            signaux: &signaux,
            rsi: Some(38.24),
            horodatage: "01/12/2026 00:00:00",
        });
        assert!(m.starts_with("⚠️ Vigilance baisse — ETHEUR"));
        assert!(m.contains("Signaux : Écart extrême\n"));
        assert!(m.contains("RSI : 38.2"));
        assert!(m.contains("Prix : 2345.68"));
        assert!(
            message_generale(DirectionAlerte::Baisse, &["BTCEUR".into()], "x")
                .contains("Le marché bascule à la baisse")
        );
    }
}
