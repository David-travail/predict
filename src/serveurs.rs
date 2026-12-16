//! Adresses des moteurs : validation de la saisie et mémoire des serveurs utilisés.
//!
//! Les serveurs sont retenus dans `.predict_connect`, dans le dossier courant de l'IHM :
//! - 1re ligne : serveur utilisé au prochain lancement (`IP:PORT`, `nom:PORT`, ou `local`
//!   pour les lanceurs `ihm.sh` / `Predict.app`, qui lisent cette ligne) ;
//! - lignes suivantes : autres serveurs récents, du plus récent au plus ancien.
//!
//! Les anciens fichiers d'une seule ligne restent valables.

use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};

/// Port du moteur pris quand la saisie n'en indique pas.
pub const PORT_DEFAUT: u16 = 8765;
/// Nombre de serveurs retenus.
const SERVEURS_MAX: usize = 10;
/// Valeur de la 1re ligne qui demande aux lanceurs le mode `--local`.
const LANCEMENT_LOCAL: &str = "local";

/// Chemin du fichier des serveurs, dans le dossier courant.
pub fn chemin_fichier() -> PathBuf {
    PathBuf::from(".predict_connect")
}

/// Valide une adresse de moteur saisie et la met sous forme `hôte:port`.
///
/// Entrée : saisie (`192.168.1.10`, `192.168.1.10:9000`, `raspberrypi.local`, `[::1]:8765`…).
/// Sortie : adresse complétée du port 8765 si besoin, ou message d'erreur pour l'utilisateur.
pub fn normaliser_adresse(saisie: &str) -> Result<String, String> {
    let saisie = saisie.trim();
    if saisie.is_empty() {
        return Err("Adresse vide.".to_string());
    }
    if let Ok(adresse) = saisie.parse::<SocketAddr>() {
        if adresse.port() == 0 {
            return Err(format!("Port invalide dans « {saisie} » (1 à 65535)."));
        }
        return Ok(adresse.to_string());
    }
    if let Ok(ip) = saisie.parse::<IpAddr>() {
        return Ok(SocketAddr::new(ip, PORT_DEFAUT).to_string());
    }
    let (hote, port) = match saisie.rsplit_once(':') {
        Some((hote, port)) => {
            let port = port
                .parse::<u16>()
                .ok()
                .filter(|p| *p != 0)
                .ok_or_else(|| format!("Port invalide dans « {saisie} » (1 à 65535)."))?;
            (hote, port)
        }
        None => (saisie, PORT_DEFAUT),
    };
    let hote_valide = !hote.is_empty()
        && hote.len() <= 253
        && hote.split('.').all(|partie| {
            !partie.is_empty()
                && !partie.starts_with('-')
                && !partie.ends_with('-')
                && partie
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    if !hote_valide {
        return Err(format!(
            "Adresse invalide : « {saisie} ». Exemples : 192.168.1.10:8765, raspberrypi.local"
        ));
    }
    Ok(format!("{hote}:{port}"))
}

/// Contenu de `.predict_connect`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServeursConnus {
    /// Vrai si la 1re ligne vaut `local` (lancement moteur + IHM par les lanceurs).
    lancement_local: bool,
    /// Serveurs du plus récent au plus ancien ; sans `local` le premier est celui du lancement.
    pub recents: Vec<String>,
}

impl ServeursConnus {
    /// Lit le fichier ; absent ou illisible : liste vide. Les lignes invalides sont ignorées.
    ///
    /// Entrée : chemin du fichier.
    /// Sortie : serveurs connus.
    pub fn charger(chemin: &Path) -> Self {
        std::fs::read_to_string(chemin)
            .map(|contenu| Self::depuis_texte(&contenu))
            .unwrap_or_default()
    }

    fn depuis_texte(contenu: &str) -> Self {
        let mut serveurs = Self::default();
        for (index, ligne) in contenu.lines().map(str::trim).enumerate() {
            if index == 0 && ligne.eq_ignore_ascii_case(LANCEMENT_LOCAL) {
                serveurs.lancement_local = true;
            } else if let Ok(adresse) = normaliser_adresse(ligne)
                && !serveurs.recents.contains(&adresse)
            {
                serveurs.recents.push(adresse);
            }
        }
        serveurs.recents.truncate(SERVEURS_MAX);
        serveurs
    }

    fn vers_texte(&self) -> String {
        let mut lignes: Vec<&str> = Vec::new();
        if self.lancement_local {
            lignes.push(LANCEMENT_LOCAL);
        }
        lignes.extend(self.recents.iter().map(String::as_str));
        let mut texte = lignes.join("\n");
        texte.push('\n');
        texte
    }

    /// Serveur à utiliser au lancement de l'IHM sans `--connect`.
    ///
    /// Sortie : dernier serveur utilisé, sauf si la 1re ligne demande le mode local.
    pub fn serveur_lancement(&self) -> Option<&str> {
        if self.lancement_local {
            None
        } else {
            self.recents.first().map(String::as_str)
        }
    }

    /// Place un serveur en tête des récents (sans doublon, 10 au plus).
    ///
    /// Entrée : adresse normalisée.
    pub fn utiliser(&mut self, adresse: &str) {
        self.recents.retain(|a| a != adresse);
        self.recents.insert(0, adresse.to_string());
        self.recents.truncate(SERVEURS_MAX);
    }

    /// Retire un serveur des récents.
    pub fn oublier(&mut self, adresse: &str) {
        self.recents.retain(|a| a != adresse);
    }

    /// Écrit le fichier (fichier temporaire puis renommage).
    ///
    /// Entrée : chemin du fichier.
    /// Sortie : erreur d'écriture éventuelle.
    pub fn enregistrer(&self, chemin: &Path) -> std::io::Result<()> {
        let temporaire = chemin.with_extension("tmp");
        std::fs::write(&temporaire, self.vers_texte())?;
        std::fs::rename(&temporaire, chemin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_et_valide_les_adresses() {
        assert_eq!(
            normaliser_adresse(" 192.168.1.10 ").unwrap(),
            "192.168.1.10:8765"
        );
        assert_eq!(
            normaliser_adresse("192.168.1.10:9000").unwrap(),
            "192.168.1.10:9000"
        );
        assert_eq!(
            normaliser_adresse("raspberrypi.local").unwrap(),
            "raspberrypi.local:8765"
        );
        assert_eq!(normaliser_adresse("pi-5:8765").unwrap(), "pi-5:8765");
        assert_eq!(normaliser_adresse("::1").unwrap(), "[::1]:8765");
        assert_eq!(normaliser_adresse("[::1]:9000").unwrap(), "[::1]:9000");
        assert!(normaliser_adresse("").is_err());
        assert!(normaliser_adresse("192.168.1.10:0").is_err());
        assert!(normaliser_adresse("192.168.1.10:99999").is_err());
        assert!(normaliser_adresse("mauvais hote").is_err());
        assert!(normaliser_adresse("hote:port").is_err());
    }

    #[test]
    fn lit_l_ancien_format_et_garde_local_en_tete() {
        let ancien = ServeursConnus::depuis_texte("192.168.1.128:8765\n");
        assert_eq!(ancien.serveur_lancement(), Some("192.168.1.128:8765"));

        let mut local = ServeursConnus::depuis_texte("local\n10.0.0.2\n");
        assert_eq!(local.serveur_lancement(), None);
        local.utiliser("10.0.0.3:8765");
        assert_eq!(local.vers_texte(), "local\n10.0.0.3:8765\n10.0.0.2:8765\n");
    }

    #[test]
    fn retient_les_serveurs_du_plus_recent_au_plus_ancien() {
        let mut serveurs = ServeursConnus::default();
        for i in 0..12 {
            serveurs.utiliser(&format!("10.0.0.{i}:8765"));
        }
        serveurs.utiliser("10.0.0.5:8765");
        assert_eq!(serveurs.recents.len(), SERVEURS_MAX);
        assert_eq!(serveurs.recents[0], "10.0.0.5:8765");
        assert_eq!(
            serveurs
                .recents
                .iter()
                .filter(|a| *a == "10.0.0.5:8765")
                .count(),
            1
        );
        serveurs.oublier("10.0.0.5:8765");
        assert_eq!(serveurs.serveur_lancement(), Some("10.0.0.11:8765"));

        let relu = ServeursConnus::depuis_texte(&serveurs.vers_texte());
        assert_eq!(relu, serveurs);
    }
}
