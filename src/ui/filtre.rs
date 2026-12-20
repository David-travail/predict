//! Filtre du journal des alertes par type (observation, vigilance, retournement…) et
//! texte de la liste à copier.

use super::{SignalVisuel, formater_paire, formater_prix, texte_niveau};
use crate::core::modeles::DirectionAlerte;
use crate::core::niveaux::NiveauAlerte;
use std::collections::HashSet;

/// Fichier où sont retenus les types d'alerte masqués.
const FICHIER_FILTRE: &str = ".predict_filtre_alertes";

/// Type d'une alerte du journal.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum CategorieAlerte {
    Observation,
    VigilanceBaisse,
    ReprisePossible,
    VigilanceGenerale,
    Retournement,
    RepriseConfirmee,
    /// Alerte de score sans niveau d'alerte.
    Score,
}

impl CategorieAlerte {
    pub const TOUTES: [CategorieAlerte; 7] = [
        CategorieAlerte::Retournement,
        CategorieAlerte::RepriseConfirmee,
        CategorieAlerte::VigilanceGenerale,
        CategorieAlerte::VigilanceBaisse,
        CategorieAlerte::ReprisePossible,
        CategorieAlerte::Observation,
        CategorieAlerte::Score,
    ];

    /// Type d'une alerte d'après son niveau et son sens.
    pub fn de(signal: &SignalVisuel) -> Self {
        let hausse = signal.direction_alerte == Some(DirectionAlerte::Hausse);
        match signal.niveau {
            NiveauAlerte::Calme => CategorieAlerte::Score,
            NiveauAlerte::Observation => CategorieAlerte::Observation,
            NiveauAlerte::Vigilance if hausse => CategorieAlerte::ReprisePossible,
            NiveauAlerte::Vigilance => CategorieAlerte::VigilanceBaisse,
            NiveauAlerte::VigilanceGenerale => CategorieAlerte::VigilanceGenerale,
            NiveauAlerte::Confirme if hausse => CategorieAlerte::RepriseConfirmee,
            NiveauAlerte::Confirme => CategorieAlerte::Retournement,
        }
    }

    pub fn libelle(self) -> &'static str {
        match self {
            CategorieAlerte::Observation => "👀 Observation",
            CategorieAlerte::VigilanceBaisse => "⚠ Vigilance baisse",
            CategorieAlerte::ReprisePossible => "🔵 Reprise possible",
            CategorieAlerte::VigilanceGenerale => "🟠 Vigilance générale",
            CategorieAlerte::Retournement => "🔴 Retournement confirmé",
            CategorieAlerte::RepriseConfirmee => "🔵 Reprise confirmée",
            CategorieAlerte::Score => "📊 Alerte de score",
        }
    }

    /// Code enregistré dans le fichier du filtre.
    fn code(self) -> &'static str {
        match self {
            CategorieAlerte::Observation => "observation",
            CategorieAlerte::VigilanceBaisse => "vigilance_baisse",
            CategorieAlerte::ReprisePossible => "reprise_possible",
            CategorieAlerte::VigilanceGenerale => "vigilance_generale",
            CategorieAlerte::Retournement => "retournement",
            CategorieAlerte::RepriseConfirmee => "reprise_confirmee",
            CategorieAlerte::Score => "score",
        }
    }
}

/// Types d'alerte masqués dans le journal ; par défaut tout est affiché.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FiltreAlertes {
    masquees: HashSet<CategorieAlerte>,
}

impl FiltreAlertes {
    /// Lit le filtre du dernier lancement (un code de type masqué par ligne).
    pub fn charger() -> Self {
        Self::depuis_texte(&std::fs::read_to_string(FICHIER_FILTRE).unwrap_or_default())
    }

    /// Retient le filtre pour le prochain lancement ; un échec d'écriture est sans conséquence.
    pub fn enregistrer(&self) {
        let _ = std::fs::write(FICHIER_FILTRE, self.vers_texte());
    }

    fn depuis_texte(texte: &str) -> Self {
        let masquees = texte
            .lines()
            .filter_map(|l| {
                CategorieAlerte::TOUTES
                    .into_iter()
                    .find(|c| c.code() == l.trim())
            })
            .collect();
        Self { masquees }
    }

    fn vers_texte(&self) -> String {
        CategorieAlerte::TOUTES
            .into_iter()
            .filter(|c| self.masquees.contains(c))
            .map(|c| format!("{}\n", c.code()))
            .collect()
    }

    pub fn affiche(&self, categorie: CategorieAlerte) -> bool {
        !self.masquees.contains(&categorie)
    }

    pub fn retient(&self, signal: &SignalVisuel) -> bool {
        self.affiche(CategorieAlerte::de(signal))
    }

    pub fn regler(&mut self, categorie: CategorieAlerte, affichee: bool) {
        if affichee {
            self.masquees.remove(&categorie);
        } else {
            self.masquees.insert(categorie);
        }
    }

    pub fn tout_afficher(&mut self) {
        self.masquees.clear();
    }

    pub fn tout_masquer(&mut self) {
        self.masquees = CategorieAlerte::TOUTES.into_iter().collect();
    }

    /// Aucun type masqué.
    pub fn complet(&self) -> bool {
        self.masquees.is_empty()
    }
}

/// Ligne de texte d'une alerte, telle qu'elle est copiée.
pub fn ligne_alerte(alerte: &SignalVisuel) -> String {
    let signaux: Vec<String> = alerte
        .signaux_detection
        .iter()
        .map(|s| format!("{} {}", s.direction.libelle(), s.signal.libelle()))
        .collect();
    let mut ligne = format!(
        "{}\t{}\t{}",
        alerte.horodatage,
        formater_paire(&alerte.symbole),
        texte_niveau(alerte)
    );
    if !signaux.is_empty() {
        ligne.push_str(&format!("\t{}", signaux.join(", ")));
    }
    ligne.push_str(&format!(
        "\t{} {} · {} · ADX {:.1} · score {}/100",
        formater_prix(alerte.prix),
        alerte.unite,
        alerte.tendance.libelle(),
        alerte.adx,
        alerte.score
    ));
    ligne
}

/// Texte des alertes retenues par le filtre, une par ligne, de la plus récente à la plus ancienne.
pub fn texte_a_copier(journal: &[SignalVisuel], filtre: &FiltreAlertes) -> String {
    journal
        .iter()
        .filter(|a| filtre.retient(a))
        .map(|a| ligne_alerte(a) + "\n")
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retient_les_types_masques_dans_son_fichier() {
        let mut filtre = FiltreAlertes::default();
        filtre.regler(CategorieAlerte::Observation, false);
        filtre.regler(CategorieAlerte::Score, false);
        let relu = FiltreAlertes::depuis_texte(&filtre.vers_texte());
        assert_eq!(relu, filtre);
        assert!(!relu.affiche(CategorieAlerte::Observation));
        assert!(relu.affiche(CategorieAlerte::Retournement));
        assert!(FiltreAlertes::depuis_texte("inconnu\n").complet());
    }

    #[test]
    fn tout_masquer_puis_tout_afficher() {
        let mut filtre = FiltreAlertes::default();
        filtre.tout_masquer();
        assert!(CategorieAlerte::TOUTES.iter().all(|c| !filtre.affiche(*c)));
        filtre.tout_afficher();
        assert!(filtre.complet());
    }
}
