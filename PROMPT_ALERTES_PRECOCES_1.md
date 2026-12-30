# Prompt – Predict : alertes précoces à plusieurs niveaux

## Contexte

Tu travailles sur **Predict** (dépôt `github.com/David-travail/predict`, branche principale `master`), un détecteur de tendances crypto en Rust (édition 2024) qui tourne en continu sur un Raspberry Pi 5 et notifie par Telegram. Ce n'est pas un robot de trading. Lis d'abord `CONTEXTE_PROJET.md` et `FONCTIONNEMENT.md` : le code fait foi.

**But du projet** : signaler un **retournement de tendance important** (exemple : une forte baisse des cryptos) le plus tôt possible, sans noyer l'utilisateur sous les fausses alertes.

**Usage visé** : l'utilisateur ne reconvertit jamais ses cryptos en euros. Pendant les baisses, il se met à l'abri **à l'intérieur de la crypto** :

- des altcoins vers le BTC ;
- puis du BTC vers un stablecoin en euros (**EURC**) ou de l'or tokenisé (**PAXG**), sur Kraken.

Il revient ensuite vers la crypto à la reprise. Les alertes doivent donc dire **quand basculer et vers quoi**, dans les deux sens.

**Problème actuel** : tous les indicateurs (EMA 200, Supertrend, ADX ≥ seuil, volume) confirment la tendance, ce qui les rend tardifs. En 1d, avec l'EMA 200, un Supertrend à ×3,5 et un ADX à 28, l'alerte arrive souvent après une grande partie du mouvement. L'ADX élevé exigé pénalise justement le début du retournement, et le score par paliers (0/40/70/100) avec un seuil de 85 impose que tout soit validé.

**Résultats du backtest sur l'historique réel (20/12/2026, voir `claude/ANALYSE_COHERENCE_ALERTES.md`)** :

- Les alertes confirmées sont cohérentes avec les vraies phases baissières, mais tardives (confirmation baissière à −35 % du sommet, haussière à +56 % du creux, en médiane).
- Les niveaux précoces (⚠️ et 🟠) n'ont **aucun avantage mesurable** face au hasard : ils restent de l'information, pas un déclencheur.
- Les réglages de confirmation d'origine sont trop lents : le filtre volume ×1,5, l'ADX à 28 et l'EMA 200 pénalisent. Nouveaux défauts : EMA 50, Supertrend ×3,0, ADX 22, volume désactivé (voir `claude/REGLAGES_INDICATEURS.md`).
- Mesure à retenir pour comparer des réglages : la **quantité finale de crypto** (sortie à la confirmation baissière, retour à la confirmation haussière), pas le prix en euros.

**Objectif** :

- ajouter des indicateurs **de détection** (précoces) à côté des indicateurs **de confirmation** existants ;
- surveiller des **rapports entre actifs** (altcoins/BTC, or/BTC) ;
- remplacer l'alerte unique par **6 niveaux**.

## Conventions à respecter (impératif)

- Tout en **français** : identifiants, commentaires, messages, journaux, documentation, commits.
- Chaque fonction publique ou importante a un commentaire de doc avec **Entrée(s)** et **Sortie**.
- Calculs d'indicateurs **purs** dans `src/indicators/`, chacun avec ses tests `#[cfg(test)]`.
- Erreurs : `Result<_, Box<dyn Error>>` ou `Result<_, String>`, avec des messages rédigés pour l'utilisateur.
- Configuration : écritures atomiques, commentaires conservés (toml_edit), nouvelles clés avec valeurs par défaut (`#[serde(default)]`) et migration des anciens fichiers.
- Protocole IHM ↔ moteur : nouveaux champs uniquement avec `#[serde(default)]`, et aucune nouvelle variante de requête sauf si elle est indispensable.
- `cargo build` sans avertissement, `cargo test` et `cargo clippy` propres.
- Jamais de jeton dans le code, les journaux ou les commits.

## Étape 0 – Lecture et plan

Lis `src/indicators/*`, `src/core/scoring.rs`, `src/core/models.rs`, ainsi que dans `src/main.rs` les fonctions `traiter_bougie`, `construire_signal`, `calculer_tendance` et `detecter_retournement`. Lis aussi `src/config.rs`, `src/protocole.rs`, `src/ui.rs`, `src/data/sources.rs` et `src/data/telegram.rs`.

Vérifie également quelles plateformes (Binance, Kraken, Coinbase) proposent **PAXG/EUR** en flux de bougies, puisque l'agrégation actuelle exige au moins deux sources concordantes.

**Propose ensuite un plan court (fichiers touchés, nouvelles structures, valeurs par défaut, solution retenue pour PAXG) et attends ma validation avant de coder.**

## Étape 1 – Indicateurs (`src/indicators/`)

### Indicateurs de détection (nouveaux, précoces)

1. **`atr.rs`** : extraire le calcul de l'ATR (Wilder) s'il est enfoui dans `supertrend.rs`, et le réutiliser partout.
2. **`rsi.rs`** : RSI de Wilder, période configurable (défaut 14).
3. **`pivots.rs`** : détection des plus hauts et plus bas locaux (pivots), avec une fenêtre de N bougies de chaque côté (défaut 5 en 1d). Un pivot n'est confirmé qu'après N bougies, pour éviter tout biais d'anticipation.
4. **`structure.rs`** : cassure de structure.
   - Baissière : clôture sous le dernier plus bas pivot, après un plus haut plus bas que le précédent (ou au minimum sous le dernier plus bas significatif).
   - Haussière : la situation symétrique.
5. **`ecart_extreme.rs`** (principe du « Chandelier exit ») :
   - Baisse : clôture < plus haut des N dernières bougies − k × ATR.
   - Hausse : clôture > plus bas des N dernières bougies + k × ATR.
   - Valeurs par défaut : N = 22, k = 3,0.
6. **`divergence.rs`** : divergence RSI.
   - Baissière : le prix fait un plus haut pivot supérieur au précédent pendant que le RSI fait un plus haut inférieur.
   - Haussière : la situation symétrique.
   - Elle n'est valable que pendant M bougies après le pivot (défaut 10).
7. **`adx.rs`** : exposer **DI+ et DI−** (le croisement compte comme signal de détection) et la **pente de l'ADX**, sans casser l'existant.

### Indicateurs de confirmation (existants, réglages révisés)

- EMA (côté du prix par rapport à la moyenne), Supertrend (sens), ADX (seuil, ou pente selon `adx_mode`), volume (> multiplicateur × SMA 20, **désactivable**).
- Le calcul ne change pas. Changent les **valeurs par défaut** : `ema_period = 50` (au lieu de 200), `supertrend_multiplier = 3.0` (au lieu de 3,5), `adx_min_threshold = 22` (au lieu de 28), et nouvelle clé `volume_actif` (booléen, `#[serde(default)]` à `true` pour les anciens fichiers, `false` dans le nouveau `parametres.toml`).
- Ajouter aussi l'option `adx_mode` (étape 3).
- Les anciennes valeurs doivent rester sélectionnables (par paire dans `parametres.toml`) pour comparer les deux jeux de réglages en parallèle.

Pour chaque indicateur, écris des tests sur des séries construites à la main (cas positifs, négatifs et limites, historique trop court).

## Étape 2 – Paires surveillées

Trois familles de paires, avec un rôle distinct pour chacune :

| Famille | Paires | Rôle |
|---|---|---|
| **Exposition** (en euros) | `BTCEUR`, `ETHEUR`, `SOLEUR`, `XRPEUR` (existantes) | Le marché baisse-t-il, en valeur absolue ? En pratique, c'est le prix en EURC. |
| **Rotation** (altcoins/BTC) | `ETHBTC`, `SOLBTC`, `XRPBTC` | Cet altcoin fait-il mieux ou moins bien que le BTC ? Sert à savoir quand passer des altcoins au BTC, et inversement. |
| **Refuge or** | `PAXGEUR`, `PAXGBTC` | L'or fait-il mieux que le BTC ? Sert à savoir quand passer du BTC à PAXG, et inversement. |

**Paires synthétiques** : ne pas ouvrir de flux pour les paires de rotation et `PAXGBTC`. Les **calculer dans le moteur** à partir des bougies en euros déjà agrégées, bougie par bougie avec la même heure d'ouverture :

- clôture = clôture A ÷ clôture B ;
- ouverture, plus haut et plus bas calculés de la même façon (approximation acceptable, à documenter) ;
- pas de volume : désactiver le critère volume pour ces paires.

Elles passent ensuite dans la même chaîne d'analyse que les autres.

**`PAXGEUR`** est la seule nouvelle source réelle. Si elle n'existe pas sur au moins deux plateformes, ajoute une clé par paire `sources_min` (défaut 2) pour autoriser une source unique (Kraken) sur cette paire, et signale-le dans l'IHM.

Configuration :

- `[paires]` dans `config.toml` avec un type : `exposition`, `rotation` ou `refuge` ;
- pour les paires synthétiques, la formule (`numerateur`, `denominateur`).

## Étape 3 – Niveaux d'alerte (`src/core/scoring.rs`, `models.rs`)

Nouveau type `NiveauAlerte` avec une **direction** (baisse ou hausse). Chaque niveau s'évalue sur bougie **clôturée** :

| Niveau | Condition | Notification | Sens pour l'utilisateur |
|---|---|---|---|
| **🟢 Calme** | Aucun signal | Aucune | Rien à faire. |
| **👀 Observation** | 1 seul signal de détection sur une paire | IHM seulement, pas de Telegram | Trop de fausses alertes à ce stade : on regarde, on ne bouge pas. |
| **⚠️ Vigilance** | Au moins `min_signaux_precoces` (défaut 2) signaux de détection concordants sur une paire, opposés à la dernière tendance confirmée | **IHM seulement par défaut** (Telegram en option, désactivé) | Information : le backtest ne montre aucun avantage face au hasard. Ne pas agir seulement sur ce niveau. |
| **🟠 Vigilance générale** | Au moins `min_paires_diffusion` (défaut 3) paires d'exposition sur 4 en Vigilance dans le même sens, **ou** toutes les paires de rotation en Vigilance baissière | **IHM seulement par défaut** (Telegram en option, désactivé) | C'est le marché entier qui bascule, mais le backtest n'y trouve pas de signal fiable. Information et bandeau dans l'IHM. |
| **🔴 Retournement confirmé** | Logique actuelle : EMA + Supertrend, plus ADX selon `adx_mode`, plus volume si activé | Telegram | **Signal d'action** : 72 % de baisse à 30 jours. Le reste passe à l'abri. |
| **🔵 Reprise confirmée** | Même logique dans le sens de la hausse | Telegram | **Signal d'action** : signal pour revenir de l'EURC ou de PAXG vers la crypto. |
| **🔵 Reprise possible** | Signaux de détection haussiers concordants | IHM seulement | Information. |

- **`adx_mode`** :
  - `seuil` : comportement actuel, valeur par défaut ;
  - `di` : croisement DI+/DI− dans le bon sens ;
  - `pente` : ADX en hausse sur 3 bougies.
- **Paires refuge** : Vigilance ou Confirmation haussière sur `PAXGBTC` = l'or surperforme le BTC. Le message doit le dire explicitement (« L'or prend le dessus sur le BTC »).
- Conserver `calculer_score` et le champ `score` pour la compatibilité.

## Étape 4 – Configuration (`config.rs`, `parametres.toml`, `config.toml`)

- Nouvelles clés de `parametres.toml`, dans `[defaut]` et par paire :
  - `rsi_period`, `pivot_fenetre`, `ecart_periode`, `ecart_atr_mult`, `divergence_validite`, `min_signaux_precoces`, `adx_mode`, `signaux_precoces_actifs` (booléen, défaut `true`), `sources_min`.
- Dans `config.toml` : `min_paires_diffusion`, ainsi que le type et la formule des paires (étape 2).
- Validation avec des messages clairs (bornes, valeurs autorisées, paire synthétique dont les composantes ne sont pas surveillées), migration silencieuse des anciens fichiers, et tests de lecture d'un ancien fichier sans ces clés.

## Étape 5 – Protocole et IHM

- Ajouter à `SignalVisuel` : `niveau`, `direction_alerte`, `rsi`, `type_paire`, `synthetique` et la liste des signaux de détection actifs, tous avec `#[serde(default)]`.
- Dans l'IHM (`ui.rs`) :
  - regrouper les paires par famille (exposition, rotation, refuge) ;
  - afficher le niveau par paire avec son icône (🟢 👀 ⚠️ 🟠 🔴 🔵) et les signaux actifs dans une info-bulle ;
  - afficher un bandeau en haut en cas de Vigilance générale ;
  - rendre les nouveaux paramètres modifiables dans l'écran de paramétrage.
- Rappeler en fin de travail qu'il faut **redéployer le moteur du Pi et l'IHM du Mac**.

## Étape 6 – Notifications Telegram

- Nouveaux types dans `[telegram.notifications]` et dans le menu « 🔔 Telegram » de l'IHM :
  - `trend_warning` (⚠️ Vigilance) ;
  - `trend_warning_global` (🟠 Vigilance générale) ;
  - `trend_recovery` (🔵 Reprise) ;
  - à côté de `trend_reversal` (🔴), qui existe déjà.
- Le message contient le niveau, la paire et sa famille, la direction, le prix, les signaux déclenchés et le RSI. Ajouter une ligne de lecture simple selon la famille :
  - rotation : « ETH faiblit face au BTC » ;
  - refuge : « L'or prend le dessus sur le BTC » ;
  - exposition : « Le marché bascule à la baisse ».
- **Anti-répétition** : une seule notification par paire, par niveau et par direction, réarmée seulement quand le niveau change (montée, confirmation, annulation ou X bougies sans signal).
- Alertes uniquement sur des **bougies clôturées**, et rien en simulation ni en rejeu.
- **Jamais de notification pour 🟢 Calme** (517 lignes sur 1 139 dans le journal d'alertes : bruit).
- Dans le journal et les messages, préciser que l'horodatage est l'heure d'**ouverture** de la bougie dont le prix affiché est la clôture ; l'alerte est émise 24 h plus tard.
- Corriger ou clarifier les lignes qui mêlent « baisse Écart extrême » et « hausse Écart extrême » sur la même alerte (dépassements haut et bas dans la fenêtre).

## Étape 7 – Mesure en backtest

En modes `BacktestPeriode` et `BacktestFichier`, ajouter un rapport console (et un fichier `rapport_<début>_<fin>.txt`) qui contient :

- La liste des **retournements majeurs réels**. Définition : sommet (ou creux) suivi d'un mouvement d'au moins X % (défaut 20 %) avant de nouveaux extrêmes.
- Pour chacun : le délai en bougies entre l'extrême et chaque niveau (Vigilance, Vigilance générale, Confirmation), ainsi que la variation de prix déjà subie à chaque alerte.
- Le nombre de **fausses alertes** par niveau, c'est-à-dire d'alertes non suivies d'un mouvement d'au moins X % dans les Y bougies (défaut 30).
- Un tableau récapitulatif par paire, y compris pour les paires de rotation.
- **Simulation sortie/retour en quantité de crypto** : départ investi à 100 %, sortie à chaque 🔴, retour à chaque 🔵, au prix de clôture de la bougie, frais configurables (défaut 0,25 % par ordre, test à 0,5 % et 1 %). Pour chaque paire : quantité finale (1,00 = tout garder), creux maximal en euros, nombre d'ordres, nombre de cycles gagnants.
- **Comparaison de jeux de réglages** : une option permet de passer plusieurs jeux (par exemple ancien et nouveau) et d'afficher les résultats côte à côte, avec un découpage en deux périodes (2020-2023 et 2024 à aujourd'hui) pour repérer le surajustement.

But : comparer objectivement les réglages. Teste au minimum sur Binance 1d de 2020 à aujourd'hui (BTC, ETH, SOL, XRP ; PAXG si l'historique existe).

## Étape 8 – Documentation et livraison

- Mettre à jour `FONCTIONNEMENT.md` (indicateurs de détection et de confirmation, familles de paires, paires synthétiques, niveaux, paramètres) et `CONTEXTE_PROJET.md` (sections 5 et 6, et points d'attention).
- Travailler sur la branche `alertes-precoces`, avec des commits en français à l'indicatif présent (« Ajoute le RSI… ») et un corps explicatif.
- Ouvrir une PR vers `master` avec un résumé et les résultats du backtest.
- **Ne rien déployer sur le Pi** : je le ferai moi-même.

## Hors périmètre (phase 2, ne pas coder maintenant)

- Taux de financement et open interest des contrats perpétuels Binance (API publique `fapi`), comme indicateurs de levier excessif.
- Unité 4h reconstruite à partir des bougies 1h.

Mentionne-les dans la PR comme pistes.
