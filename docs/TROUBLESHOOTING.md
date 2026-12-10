# Dépannage

## « Permission denied » / statut N/A

**Cause** : la lecture SMART nécessite souvent root (`CAP_SYS_RAWIO`).

**Solutions, au choix** :

```bash
sudo diskscope --health
# autoriser explicitement le binaire (risque à évaluer) :
sudo setcap cap_dac_read_search,cap_sys_rawio+ep "$(command -v diskscope)"
# ou ajouter l'utilisateur au groupe disk (accès brut à tous les disques) :
sudo usermod -aG disk "$USER"   # puis se reconnecter
# ou règles udev personnelles pour ajuster les permissions du disque
```

DiskScope n'élève jamais ses privilèges seul et ne lance jamais `sudo`.
Le message d'erreur inclut cette piste.

## « No SMART tool found »

Installer `smartmontools` (recommandé) :

- Arch : `sudo pacman -S smartmontools`
- Debian/Ubuntu : `sudo apt install smartmontools`
- Fedora : `sudo dnf install smartmontools`
- openSUSE : `sudo zypper install smartmontools`
- Alpine : `sudo apk add smartmontools`
- Gentoo : `sudo emerge smartmontools`

Pour NVMe uniquement, `nvme-cli` suffit si `smartctl` est absent.

## Aucun disque détecté

1. Vérifier la source sysfs : `ls /sys/class/block`.
2. Vérifier les nœuds : `ls -l /dev/sd* /dev/nvme*`.
3. DiskScope ignore volontairement `loop`, `ram`, `zram`, `dm-*`, `md*`,
   `sr*`, `nbd`, etc. Les disques derrière un RAID logiciel MD apparaissent
   comme `md*` : ce ne sont pas des disques physiques SMART.
4. En conteneur, `/sys` ou `/dev` peut être filtré : monter les hôtes ou
   utiliser `DISKSCOPE_SYSFS_ROOT` / `DISKSCOPE_DEV_ROOT` si pertinent.
5. En VM, le disque virtuel peut ne pas exposer SMART (c'est normal) :
   DiskScope affiche alors « SMART unavailable ».

## Disque USB non supporté

Les ponts USB-SATA/USB-NVMe doivent laisser passer les commandes SMART.
DiskScope essaie automatiquement `-d sat` si l'ouverture échoue sur un disque
USB. Si le pont ne le permet pas, l'erreur est affichée explicitement ; il n'y
a pas de fausse valeur à zéro.

## NVMe non détecté

- Vérifier `/sys/class/block/nvme0n1`.
- `smartctl -a /dev/nvme0n1` doit fonctionner.
- Sans smartctl, installer `nvme-cli` (`nvme smart-log /dev/nvme0n1`).
- Les contrôleurs RAID matériels peuvent masquer le NVMe.

## Le disque est en veille / il tourne pour rien

`smartctl` peut réveiller un disque en veille. DiskScope n'ajoute pas
d'option de sommeil par défaut ; évitez `--watch` sur des disques HDD
endormis, ou utilisez un intervalle raisonnable.

## La TUI est illisible / couleurs bizarres

- Désactiver les couleurs : `ui.color = false` dans la configuration, ou
  `NO_COLOR=1 diskscope`.
- Forcer la disposition compacte : `ui.compact = true`.
- Vérifier que le terminal a au moins ~60 colonnes ; en dessous, DiskScope se
  rabat sur la liste seule.
- En cas de terminal cassé après un crash : `reset` ou `stty sane`.

## La copie (`y`) ne semble rien faire

DiskScope utilise OSC 52 (presse-papiers du terminal) : cela fonctionne dans
les terminaux modernes, y compris via SSH, mais pas dans tous (ou si le
multiplexeur/terminal désactive OSC 52). Le statut de l'opération s'affiche en
pied d'écran.

## Configuration invalide

```console
$ diskscope --list
diskscope: invalid configuration: temperature_warning_c (90) must be lower than temperature_critical_c (60)
```

Corriger le fichier (`diskscope config --show` pour voir les valeurs
effectives) ou repartir des défauts :

```bash
mv ~/.config/diskscope/config.toml ~/.config/diskscope/config.toml.bak
diskscope config --init
```

## Usure SSD affichée N/A ou incohérente

DiskScope n'affiche un pourcentage d'usure que lorsque la sémantique de
l'attribut est documentée pour le fabricant :

- Crucial/Micron : ID 202 `Percent_Lifetime_Remain` (VALUE = durée de vie
  restante) ;
- Samsung : ID 231 `SSD_Life_Left` (VALUE = durée de vie restante) ;
- Intel : ID 233 `Media_Wearout_Indicator` ;
- NVMe : champ officiel `Percentage Used`.

Pour tout autre modèle, l'affichage est `N/A` : c'est volontaire. L'ID 173
(`Ave_Block-Erase_Count`) est un compteur d'effacements, jamais un pourcentage
d'usure. Les valeurs brutes restent visibles dans l'onglet Attributs.

Si votre disque est un SSD d'un autre fabricant et que vous disposez de la
documentation constructeur de l'attribut, ouvrez une issue avec le modèle, la
liste SMART complète et la source de la documentation.

## Base d'historique corrompue

Sauvegarder puis recréer :

```bash
mv ~/.local/share/diskscope/history.db ~/history.db.bak
rm -f ~/.local/share/diskscope/history.db-wal ~/.local/share/diskscope/history.db-shm
diskscope history     # recrée une base vide
```

DiskScope refuse une base dont le schéma est plus récent que la version
supportée, plutôt que de la corrompre.

## « device not found »

Le nom passé à `--device` ne correspond à aucun disque détecté. Vérifier avec :

```bash
diskscope --list
diskscope --device sda
diskscope --device /dev/sda
diskscope --device S3Z1NB0K123456   # numéro de série
```

Un disque virtuel sans SMART reste sélectionnable par chemin/nom.

## Codes de retour inattendus

- `1` : erreur réelle (config, argument, disque inconnu, base…).
- `2` : au moins un disque en avertissement.
- `3` : au moins un disque critique.
- `0` : tout va bien, ou données indisponibles (statut N/A).

Un statut `N/A` (permissions, outil absent) n'est pas un code d'échec : c'est
une absence d'information, pas un disque défectueux.

## Compilation : SQLite introuvable

```console
error: could not find system library 'sqlite3'
```

Installer les en-têtes SQLite (`libsqlite3-dev`, `sqlite-devel`,
`sqlite-dev`…) ou compiler SQLite embarqué :

```bash
cargo build --release --features bundled-sqlite
```

(cela nécessite un compilateur C).

## Compilation : `linker cc not found`

Installer un compilateur C / linker (`gcc`, `clang` ou équivalent) : Rust en a
besoin pour produire un binaire sur Linux.
