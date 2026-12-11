# DiskScope

**CrystalDiskInfo pour Linux, en terminal.** DiskScope surveille la santé des
disques (SMART), garde un historique local, lève des alertes contextualisées et
propose une interface TUI complète ainsi qu'une CLI scriptable.

Dépôt : <https://github.com/AstolfoHC/DiskScope>

```
┌ DiskScope v0.1.0 ─ 3 disk(s)  ▲ 1 warning   updated 2026-12-09 12:00:00   auto 5s ┐
┌ Disks 3/3 · filter: all ──────────────────┐ ┌ /dev/nvme0n1 ──────────────────────────┐
│ ▶ ● OK    /dev/nvme0n1   38°C  Samsung…   │ │ 1 Overview · 2 Attributes · 3 History  │
│   ▲ WARN  /dev/sda       47°C  Samsung…   │ │ 4 Alerts                               │
│   ● OK    /dev/sdb       38°C  ST4000…    │ │                                        │
│                                          │ │ Samsung SSD 990 PRO 1TB  /dev/nvme0n1   │
│                                          │ │ Vendor:        Samsung                 │
│                                          │ │ Serial:        S6Z1NJ0T123456          │
│                                          │ │ Capacity:      1.0 TB                  │
│                                          │ │ Health: ▲ Warning                     │
│                                          │ │ SMART                                 │
│                                          │ │ Temperature:   38 °C                   │
│                                          │ │ Power-on:      500 h (20d 20h)          │
└──────────────────────────────────────────┘ └────────────────────────────────────────┘
 q quit  ? help  r refresh  a auto  / search  f filter  Tab tabs  PgUp/PgDn scroll  y copy
```

## Fonctionnalités

- Détection automatique des disques via `/sys/class/block`, enrichie par
  `udev` et `smartctl --scan` lorsqu'ils sont disponibles.
- Lecture SMART SATA/ATA, NVMe (smartctl ou nvme-cli en repli), et compteurs
  SCSI/SAS de base.
- Interprétation d'usure SSD centralisée et prudente : durée de vie restante,
  usure consommée, `Percentage Used` NVMe et « inconnu » sont distingués ; un
  compteur d'effacements de blocs n'est jamais converti en pourcentage d'usure.
- Analyse de santé contextualisée : un seul attribut non nul produit un
  avertissement, jamais un verdict de disque mort.
- TUI interactive (ratatui) : tableau de bord, fiche détaillée, attributs,
  historique de température, alertes, recherche, filtres, rafraîchissement
  automatique configurable, disposition adaptée aux petits terminaux.
- CLI complète avec sortie texte ou JSON valide, codes de retour exploitables
  en scripts.
- Historique SQLite (XDG) : températures, métriques SMART, usure, alertes,
  comparaison de mesures.
- Alertes par franchissement de seuils et par variation (secteurs réalloués,
  secteurs instables, erreurs NVMe, CRC, usure, température).
- Strictement en lecture seule vis-à-vis des disques ; aucune élévation de
  privilèges automatique.
- Aucune dépendance à un gestionnaire de paquets ou à une distribution
  particulière.

## Aperçu CLI

```console
$ diskscope --list
DEVICE    TYPE  IFACE  MODEL                SERIAL        CAPACITY  REMOVABLE
--------  ----  -----  -------------------  ------------  --------  ---------
/dev/sda  SSD   SATA   Samsung SSD 860 EVO  S3Z1NB0K1234  500 GB
/dev/sdb  HDD   SATA   ST4000DM004-2CV104   ZFN12345      4.0 TB

$ diskscope --health
DEVICE    HEALTH    TEMP  WEAR  MODEL               ISSUE
--------  --------  ----  ----  ------------------  -----
/dev/sda  ● OK      31°C  n/a   Samsung SSD 860 EVO -
/dev/sdb  ▲ WARN    47°C  n/a   ST4000DM004-2CV104  reallocated_sectors

1 good, 1 warning, 0 critical, 0 unknown

$ diskscope --device /dev/nvme0n1 --json | jq '.devices[0].smart.nvme.percentage_used'
4
```

## Compatibilité

| Distribution | Statut |
| --- | --- |
| Arch Linux et dérivées (CachyOS, Manjaro, EndeavourOS) | Ciblée ; PKGBUILD fourni |
| Debian et dérivées (Ubuntu, Mint) | Ciblée ; packaging Debian fourni |
| Fedora | Ciblée ; compilation depuis les sources |
| openSUSE | Ciblée ; compilation depuis les sources |
| Alpine Linux | Ciblée ; build musl possible (voir « Binaire statique ») |
| Gentoo | Ciblée ; compilation depuis les sources |
| Autres distributions Linux récentes | Interfaces standard Linux uniquement |

DiskScope n'utilise que des interfaces standard : sysfs, `smartctl`,
`nvme-cli`, SQLite, XDG. Aucune API propre à une distribution n'est utilisée.
Le code a été compilé et testé dans l'environnement de développement fourni
(Linux, Rust stable) ; les paquets Arch/Debian fournis sont des gabarits
documentés qui n'ont pas pu être construits dans cet environnement sans les
outils de packaging correspondants. Les tests, eux, ne dépendent d'aucun
matériel.

## Dépendances

**Compilation**

- Rust 1.80+ (`rustc`, `cargo`)
- Les bibliothèques de développement SQLite (`libsqlite3-dev`,
  `sqlite-devel`, `sqlite-dev`…) **ou** l'option Cargo `bundled-sqlite`
  (nécessite alors un compilateur C).

**Exécution**

- Linux avec `/sys` monté (standard).
- `smartmontools` (recommandé) : fournit `smartctl`, nécessaire pour les
  données SMART SATA/SAS/USB.
- `nvme-cli` (optionnel) : utilisable pour les disques NVMe si `smartctl`
  n'est pas installé.
- SQLite est linké via la bibliothèque système (`libsqlite3.so`), fournie par
  la distribution.

Sans `smartctl` ni `nvme-cli`, DiskScope reste utilisable en inventaire
matériel (`--list`) et indique clairement que les données SMART sont
indisponibles.

## Installation

### Installation en une commande (toutes distributions)

```bash
git clone https://github.com/AstolfoHC/DiskScope.git && cd DiskScope && ./packaging/quick-install.sh
```

Le script détecte le gestionnaire de paquets de la distribution
(`pacman`, `apt`, `dnf`, `zypper`, `apk`, `emerge`), affiche les paquets
nécessaires (Rust, en-têtes SQLite, pkg-config, compilateur, smartmontools),
demande confirmation, compile puis installe DiskScope. Il n'exécute rien sans
l'avoir affiché.

Options utiles :

```bash
./packaging/quick-install.sh --dry-run                  # affiche sans exécuter
./packaging/quick-install.sh --yes                      # sans confirmation
./packaging/quick-install.sh --no-deps                  # dépendances déjà présentes
./packaging/quick-install.sh --prefix "$HOME/.local"    # installation sans root
```

Voir [docs/INSTALL.md](docs/INSTALL.md) pour le détail. En bref :

### Mettre à jour

```bash
cd DiskScope && ./packaging/update.sh
```

Le script fait un `git pull --ff-only`, **désinstalle l'ancienne version**
(sans supprimer la configuration ni l'historique) puis **réinstalle**. Options :
`--prefix DIR`, `--no-deps`, `--no-pull`, `--clean`, `--yes`, `--dry-run`.

### Nettoyage après installation

```bash
./packaging/quick-install.sh --clean    # supprime target/ après installation
# ou
./packaging/update.sh --clean
```

Si vous n'avez plus besoin des sources, le répertoire cloné peut être supprimé
manuellement (vérifiez son contenu d'abord ; `update.sh` ne fonctionnera plus
sans un nouveau clone) :

```bash
rm -rf /chemin/vers/DiskScope
```

Pour supprimer aussi la configuration et l'historique lors d'une
désinstallation :

```bash
packaging/uninstall.sh --purge
```

### Arch Linux

```bash
# depuis le répertoire parent, avec un dossier nommé diskscope
tar --exclude=target -czf diskscope-0.1.0.tar.gz diskscope
cd diskscope/packaging/arch
makepkg -si
```

### Debian / Ubuntu

```bash
sudo apt install debhelper cargo rustc libsqlite3-dev pkg-config
cp -r packaging/debian .
dpkg-buildpackage -us -uc -b
sudo apt install ../diskscope_0.1.0_amd64.deb
```

### Compilation et installation manuelles

```bash
cargo build --release --locked
sudo packaging/install.sh          # préfixe /usr/local
# ou sans root :
packaging/install.sh --prefix "$HOME/.local"
```

Pré-requis de compilation sur Debian/Ubuntu :

```bash
sudo apt install cargo rustc libsqlite3-dev pkg-config
```

Sur Arch : `sudo pacman -S rust sqlite`.
Sur Fedora : `sudo dnf install cargo rust sqlite-devel`.
Sur openSUSE : `sudo zypper install cargo rust sqlite3-devel`.
Sur Alpine : `sudo apk add cargo rust sqlite-dev`.
Sur Gentoo : `emerge dev-lang/rust dev-db/sqlite`.

Dépendances d'exécution optionnelles : `smartmontools`, `nvme-cli`.

### Binaire statique (musl)

Le binaire par défaut est dynamique (glibc + libsqlite3). Pour un binaire
autonome :

```bash
rustup target add x86_64-unknown-linux-musl
# un compilateur C et musl-gcc sont nécessaires pour SQLite embarqué
cargo build --release --locked --target x86_64-unknown-linux-musl \
      --features bundled-sqlite
```

Le binaire est alors `target/x86_64-unknown-linux-musl/release/diskscope`.
Cette configuration n'a pas pu être validée dans l'environnement de
développement actuel, qui ne dispose pas de chaîne musl ni de compilateur C ;
la commande est la configuration standard attendue, documentée à titre
indicatif.

### Désinstallation

```bash
sudo packaging/uninstall.sh                 # garde config + historique
sudo packaging/uninstall.sh --purge         # supprime aussi config + historique
```

Avec `--prefix "$HOME/.local"` si installation utilisateur.

## Utilisation

### CLI

```bash
diskscope                      # TUI si terminal, inventaire sinon
diskscope --list               # inventaire matériel rapide (sans SMART)
diskscope --device /dev/sda     # fiche d'un disque
diskscope --device /dev/nvme0n1 --smart   # attributs SMART complets
diskscope --all                # tous les disques, SMART complet
diskscope --temperature        # températures
diskscope --health             # synthèse de santé
diskscope --json               # inventaire JSON
diskscope --watch              # rafraîchissement continu
diskscope --watch=10 --health  # toutes les 10 secondes
diskscope --version
```

Sous-commandes :

```bash
diskscope history                       # disques enregistrés
diskscope history --device /dev/sda      # 20 dernières mesures
diskscope history --device /dev/sda --compare
diskscope alerts                        # alertes enregistrées
diskscope alerts --device /dev/sda
diskscope config --path
diskscope config --show
diskscope config --init
```

`--device` accepte un nœud (`/dev/sda`), un nom noyau (`sda`), un modèle ou un
numéro de série. Quand le numéro de série n'est connu que par SMART, DiskScope
interroge les disques en lecture pour établir la correspondance.

#### JSON

Toutes les commandes acceptent `--json`. Enveloppe stable :

```json
{
  "version": "0.1.0",
  "generated_at": 1790000000,
  "generated_at_human": "2026-12-09 12:00:00",
  "command": "health",
  "devices": [
    {
      "path": "/dev/sda",
      "name": "sda",
      "vendor": "ATA",
      "model": "Samsung SSD 860 EVO 500GB",
      "serial": "S3Z1NB0K123456",
      "capacity_bytes": 500107862016,
      "disk_type": "ssd",
      "interface": "sata",
      "removable": false,
      "rotational": false,
      "smart": { "...": "..." },
      "health": { "status": "good", "findings": [] },
      "alerts": []
    }
  ]
}
```

Les valeurs inconnues sont `null`, jamais `0`. `command` vaut `list`,
`health`, `temperature`, `device`, `all`, ou `watch:<mode>`. En mode
`--watch --json`, un objet JSON compact est émis par ligne (NDJSON).

#### Codes de retour

| Code | Signification |
| --- | --- |
| 0 | Succès, aucun disque en avertissement/critique |
| 1 | Erreur d'usage ou d'exécution (config invalide, disque inconnu, base…) |
| 2 | Au moins un disque en avertissement |
| 3 | Au moins un disque en état critique |

```bash
diskscope --health --json >/dev/null || echo "attention: code $?"
```

### TUI

`diskscope` sans argument dans un terminal ouvre l'interface.

| Touche | Action |
| --- | --- |
| `↑` `↓` / `k` `j` | Sélectionner un disque |
| `g` / `G` | Premier / dernier disque |
| `Tab` / `←` `→` | Changer d'onglet de détail |
| `1` `2` `3` `4` | Vue d'ensemble / Attributs / Historique / Alertes |
| `/` | Rechercher (Entrée valide, Échap efface) |
| `f` | Filtre : tous → problèmes → sains |
| `r` | Rafraîchir maintenant |
| `a` | Activer/désactiver le rafraîchissement auto |
| `+` / `-` | Ajuster l'intervalle |
| `PgUp` / `PgDn` | Défiler le panneau de détail |
| `y` | Copier un résumé du disque (OSC 52, fonctionne en SSH) |
| `?` / `F1` | Aide |
| `m` | Afficher/masquer la mascotte du thème |
| `t` / `T` | Thème suivant / précédent |
| `b` | Activer/désactiver le fond coloré |
| `5` | Panneau « Theme » (thèmes, fond, mascotte) |
| `q` / `Ctrl+C` | Quitter |

Couleurs : vert = OK, jaune = avertissement, rouge = critique, gris =
indisponible. Chaque état est aussi écrit en toutes lettres (`OK`, `WARN`,
`CRIT`, `N/A`) : l'interface reste lisible en terminal monochrome. Sur un
terminal étroit ou bas, la liste et le détail s'empilent automatiquement.

### Thèmes et mascotte

- `t` / `T` changent de thème à la volée : `default`, `aoi`, `sakura`, `midnight`.
- `b` active/désactive le fond coloré du thème.
- `m` affiche la mascotte ASCII du thème (ou votre propre fichier ASCII).
- `5` ouvre le panneau « Theme » dans le détail : thème courant, fond, liste
  des thèmes et raccourcis.

```toml
[ui]
theme = "aoi"
background = true
mascot_file = "/home/moi/mascotte.txt"   # optionnel
```

Les thèmes ne modifient que l'apparence (couleurs, fond, mascotte) ; les
couleurs de santé vert/jaune/rouge restent sémantiques et les marqueurs texte
restent affichés. Une image pixel en fond d'écran n'est pas portable dans une
TUI : DiskScope affiche une mascotte ASCII, pas un PNG/JPEG.

La TUI enregistre une mesure à chaque rafraîchissement dans l'historique
(quand celui-ci est activé).

## Attributs SMART

DiskScope normalise les attributs par leur ID standard tout en conservant le
nom et la valeur brute du fabricant. Un attribut absent est affiché `n/a`,
jamais `0`. Voir [docs/SMART-ATTRIBUTES.md](docs/SMART-ATTRIBUTES.md) pour la
signification de chaque champ SATA/NVMe et la logique d'analyse.

Principe d'alerte :

- un secteur réalloué, en attente ou non corrigeable non nul → **avertissement**
  (avec explication) ;
- plusieurs indicateurs média corrélés → **critique** ;
- verdict SMART du disque en échec ou `critical_warning` NVMe → **critique** ;
- erreurs CRC → avertissement orienté câble/connecteur, pas disque ;
- température : seuils configurables (50 °C / 60 °C par défaut) ;
- usure SSD : seuils configurables (80 % / 95 % par défaut).

## Historique et alertes

L'historique est stocké dans
`${XDG_DATA_HOME:-~/.local/share}/diskscope/history.db` (SQLite, WAL).
Chaque mesure contient les métriques clés et un instantané JSON SMART complet.
Par défaut, une mesure est enregistrée au plus toutes les 5 minutes
(`history.min_interval_secs = 300`) afin de ne pas faire grossir la base à
chaque rafraîchissement de la TUI ; la purge suit `history.retention_days`
(180 jours par défaut).

Les alertes sont calculées par comparaison avec la mesure précédente : pas de
répétition tant que la valeur ne change pas. Elles sont affichées dans la TUI
(onglet Alertes), dans `--watch` et consultables via `diskscope alerts`.

## Permissions

La lecture SMART nécessite souvent root (accès bas niveau au disque).
DiskScope :

- fonctionne sans root pour tout ce qui est lisible (inventaire sysfs) ;
- détecte les refus de permission et affiche un message explicite avec une
  piste d'action ;
- n'appelle **jamais** `sudo` ni aucun mécanisme d'élévation de privilèges.

Options manuelles selon votre politique de sécurité :

```bash
sudo diskscope --health
# ou autoriser le binaire pour votre utilisateur (conscient des risques) :
sudo setcap cap_dac_read_search,cap_sys_rawio+ep "$(command -v diskscope)"
# ou ajouter l'utilisateur au groupe disk (accès brut à tous les disques) :
sudo usermod -aG disk "$USER"   # puis se reconnecter
# ou ajuster les permissions du nœud /dev concerné (règles udev personnelles)
```

DiskScope est strictement en lecture seule concernant les disques : seules des
commandes informatives sont lancées (`smartctl -a`, `smartctl --scan`,
`nvme id-ctrl`, `nvme smart-log`, `udevadm info`). Aucune écriture, formatage,
mise à jour de firmware ou modification de configuration de périphérique.

## Configuration

Fichier : `~/.config/diskscope/config.toml` (respecte `XDG_CONFIG_HOME`).

```toml
refresh_interval_secs = 5

[thresholds]
temperature_warning_c = 50
temperature_critical_c = 60
reallocated_warning = 1
pending_warning = 1
nvme_media_errors_warning = 1
wear_warning_percent = 80
wear_critical_percent = 95

[history]
enabled = true
retention_days = 180
min_interval_secs = 300

[ui]
color = true
compact = false
hide_unknown = false
history_points = 90
theme = "default"
background = true
# mascot_file = "/home/moi/mascotte.txt"
```

Créer le fichier par défaut : `diskscope config --init`.
Les valeurs manquantes prennent les défauts. Une configuration incohérente
(par ex. seuil d'avertissement ≥ seuil critique) est refusée avec un message
explicite.

## Tests

```bash
cargo test --locked
```

La suite couvre : parsing SATA/NVMe/SCSI sur fixtures smartctl réalistes,
modèles de disques variés, données absentes (jamais zéro), erreurs de
permissions, commandes manquantes, détection sysfs factice, analyse de santé,
moteur d'alertes, base SQLite, rendu TUI (TestBackend), CLI de bout en bout
avec faux `smartctl` et faux sysfs, validité JSON, codes de retour.
Aucun disque physique n'est nécessaire.

## Architecture

```
src/
  config.rs      configuration XDG, validation
  device/        modèle et détection sysfs/udev/smartctl --scan
  smart/         runner injectable, lecteur, parsers SATA/NVMe/SCSI
  health.rs      analyse contextualisée
  alerts.rs      règles de seuils et de variation
  history.rs     SQLite, purge, comparaison
  cli/           argumentaire clap, rendu texte/JSON, codes de retour
  tui/           état, navigation, rendu ratatui
```

La logique métier (bibliothèque) est séparée de l'affichage. Voir
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Dépannage

Voir [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md). Cas fréquents :

- **`Permission denied`** : lancer avec `sudo`, ou accorder explicitement les
  droits (voir Permissions).
- **`No SMART tool found`** : installer `smartmontools` (et/ou `nvme-cli`).
- **Aucun disque détecté** : vérifier `/sys/class/block`, les permissions des
  nœuds `/dev`, et que le disque n'est pas masqué (VM sans passthrough).
- **USB non supporté** : le pont USB-SATA doit laisser passer les commandes
  SMART ; sinon DiskScope affiche une erreur explicite plutôt qu'un faux zéro.
- **TUI illisible** : essayer `ui.color = false` ou `ui.compact = true`.

## Limites connues

- Les valeurs SMART dépendent fortement des fabricants : DiskScope conserve
  toujours la valeur brute et ne prétend pas normaliser chaque champ propriétaire.
- La température NVMe peut être exprimée en kelvin par certains outils ; la
  valeur est normalisée au-delà de 200 (impossible en Celsius pour un disque).
- Le support USB dépend du pont du fabricant.
- Les compteurs SCSI/SAS sont interprétés de façon basique (défauts, erreurs
  non corrigées).
- Le binaire statique musl n'est pas produit par défaut et sa configuration
  n'a pas pu être vérifiée dans l'environnement de développement actuel.

## Licence

MIT. Voir [LICENSE](LICENSE).
