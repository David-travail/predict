use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bougie {
    pub symbole: String,
    pub unite_temps: String,
    pub instant_ouverture: DateTime<Utc>,
    pub ouverture: f64,
    pub haut: f64,
    pub bas: f64,
    pub cloture: f64,
    pub volume: f64,
    pub cloturee: bool,
}

/// Sens de la tendance de fond.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Tendance {
    Haussiere,
    Baissiere,
    #[default]
    Neutre,
}

impl Tendance {
    /// Retourne le libellé affiché pour cette tendance.
    ///
    /// Entrée : tendance courante.
    /// Sortie : libellé statique avec son indicateur visuel.
    pub fn libelle(self) -> &'static str {
        match self {
            Tendance::Haussiere => "HAUSSE 📈",
            Tendance::Baissiere => "BAISSE 📉",
            Tendance::Neutre => "NEUTRE ➖",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyseTechnique {
    pub tendance: Tendance,
    pub valeur_adx: f64,
    pub adx_valide: bool,
    pub moyenne_volume: f64,
    pub volume_valide: bool,
}

/// Sens d'un signal de détection ou d'une alerte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DirectionAlerte {
    Baisse,
    Hausse,
}

impl DirectionAlerte {
    /// Sens opposé.
    pub fn opposee(self) -> Self {
        match self {
            DirectionAlerte::Baisse => DirectionAlerte::Hausse,
            DirectionAlerte::Hausse => DirectionAlerte::Baisse,
        }
    }

    /// Libellé court (« baisse », « hausse »).
    pub fn libelle(self) -> &'static str {
        match self {
            DirectionAlerte::Baisse => "baisse",
            DirectionAlerte::Hausse => "hausse",
        }
    }

    /// Direction correspondant à une tendance de fond.
    ///
    /// Entrée : tendance.
    /// Sortie : `None` pour une tendance neutre.
    pub fn depuis_tendance(tendance: Tendance) -> Option<Self> {
        match tendance {
            Tendance::Haussiere => Some(DirectionAlerte::Hausse),
            Tendance::Baissiere => Some(DirectionAlerte::Baisse),
            Tendance::Neutre => None,
        }
    }
}

/// Famille d'une paire, qui donne le sens de ses alertes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TypePaire {
    /// Prix en euros : le marché baisse-t-il en valeur absolue ?
    #[default]
    Exposition,
    /// Altcoin / BTC : l'altcoin fait-il mieux ou moins bien que le BTC ?
    Rotation,
    /// Or tokenisé (PAXG) : l'or fait-il mieux que le BTC ?
    Refuge,
}

impl TypePaire {
    /// Libellé de la famille, pour l'IHM et les messages.
    pub fn libelle(self) -> &'static str {
        match self {
            TypePaire::Exposition => "Exposition (en euros)",
            TypePaire::Rotation => "Rotation (altcoins / BTC)",
            TypePaire::Refuge => "Refuge or",
        }
    }
}
