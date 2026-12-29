# OxIDentity

*Oxide + identity: pasjes met een roestrandje.* Ontwerpen, printen en coderen in één desktopprogramma in Rust, voor Windows, Linux en macOS. In het Nederlands en Engels.

*Design, print and encode ID cards. The program is in Dutch and English; it follows your system language and you can switch at the top right of the start screen or in the File menu.*

## Wat kan het

- **Ontwerpen**: sjablonen, slepen met uitlijnhulp, lagen, voor- en achterkant, tekst, foto's, vormen en 12 barcodesoorten (QR, Data Matrix, PDF417, Code 128, EAN en meer).
- **Meerdere sjablonen per project**: één project kan verschillende soorten passen bevatten, bijvoorbeeld een toegangspas én een bezoekerspas. Elk sjabloon heeft zijn eigen ontwerp, velden, personen en printgeschiedenis. Wisselen gaat met de balk bovenaan; met *Dit sjabloon…* neemt u personen over van een ander sjabloon (velden met dezelfde naam worden gevuld).
- **Projecten**: het startscherm toont uw projecten met een plaatje, het aantal kaarten en hoeveel er geprint zijn. U zoekt er op naam of chipnummer door alle projecten tegelijk.
- **Kaarten bijhouden**: per kaart ziet u wanneer en hoe vaak die geprint is. U print met één keuze alleen wat nog niet geprint is.
- **Gegevens**: Excel of CSV inlezen, foto's worden op bestandsnaam gekoppeld. Velden zoals `{Voornaam}` worden per pas ingevuld. Een kolom kan ook zelf willekeurige nummers uitdelen: klik op de kolomnaam en kies *Willekeurig nummer*. Een pas houdt zijn nummer.
- **Printen**: kaartprinters via hun driver, gewone printers (meerdere kaarten per A4), PDF en PNG.
- **Chip**: MIFARE Classic, Ultralight, NTAG en NFC-inhoud op ISO 14443-4-kaarten, via elke PC/SC-lezer.
- **Delen**: *Bestand > Ontwerp delen zonder gegevens* maakt een bestand zonder personen en hun foto's.

- **Nietje**: dezelfde als in pixelslop en webbouw, met tips per scherm. Klik erop voor de volgende tip; *zzz* geeft 10 minuten rust. Uitzetten kan op het startscherm of in het menu *Bestand*.

## Starten

Download de kant-en-klare versie bij de laatste geslaagde run onder **Actions > CI > Artifacts**, pak hem uit en start in die map het installatiescript:

| Systeem | Opdracht |
|---|---|
| Linux | `bash install.sh` |
| macOS | `bash install-mac.sh` |
| Windows (PowerShell) | `powershell -ExecutionPolicy Bypass -File .\install.ps1` |

OxIDentity staat daarna in het programmamenu (op macOS in *Programma's*) en opent `.roest`-bestanden met een dubbelklik. Weer verwijderen: `bash install.sh --uninstall` (macOS: `bash install-mac.sh --uninstall`), of op Windows via *Geïnstalleerde apps*. Ontwerpen en instellingen blijven staan.

Vanuit de broncode werken dezelfde scripts ook; ze bouwen OxIDentity dan eerst. Op een Raspberry Pi of ander arm64-systeem met Linux is dat de manier, want daarvoor is er geen kant-en-klare versie. Zonder installeren starten kan altijd: `cargo run --release -p oxidentity`.

## Printers

OxIDentity print via de driver van de fabrikant. Installeer die eerst; daarna staat de printer in de lijst.
Zebra, Magicard, Polaroid, HID Fargo, Evolis, Entrust Datacard, Matica, IDP, Seaory, HiTi, Nisca, Pointman, Dascom, SwiftColor, Authentys en Javelin worden op naam herkend. Andere merken werken op dezelfde manier.

- **Lint, overlay, dubbelzijdig**: op Windows via *Driverinstellingen*, op Linux en macOS via *Driveropties*.
- **Zwart paneel (K)**: zet bij een onderdeel *Zwart uit het K-paneel* aan. Het wordt dan zuiver zwart, zonder zachte randen. Of het zwarte lint gebruikt wordt, beslist de driver.
- **Evolis Zenius**: print enkelzijdig. Bij een ontwerp met achterkant kiest u *Alleen voorkant* en daarna *Alleen achterkant*.
- **Evolis Primacy**: bestaat enkel- en dubbelzijdig. Kies bij de enkelzijdige uitvoering ook één kant per keer.
- **Evolis op Linux**: installeer het `.deb`-pakket van Evolis. Staat zwart daar niet op het zwarte lint, dan toont OxIDentity de knop *Zwart lint gebruiken*.
- **Magneetstrip**: alleen op Windows, met een tekstcommando dat de driver herkent. Voor Fargo en Magicard is een beginwaarde ingevuld; controleer die in de driverhandleiding en test met één kaart.

## Echtheidskenmerk in de lak

Kaartprinters leggen een doorzichtige laklaag (overlay, het O-paneel van YMCKO-lint) over de print. Een patroon daarin is te zien als u de pas kantelt en komt niet mee op een kopie. Kies bij *Ontwerp* de knop *Echtheidskenmerk in de lak*: golflijnen, vissen, Nietje, uw eigen logo, of tekst en velden die per pas verschillen. Elk ander onderdeel kan ook, met het vinkje *In de laklaag*. Op het scherm heeft het patroon een parelmoerglans.

Standaard komt de lak overal behalve in het patroon, zodat de pas beschermd blijft. Dit is een zichtbaar kenmerk, geen hologram: wie dezelfde printer heeft, kan het namaken.

- **Evolis op Linux**: het patroon gaat vanzelf mee. De driver leest het uit `/etc/printers/<printer>/`; die map zet u één keer klaar met de knop *Map klaarzetten*.
- **Andere printers, Windows en macOS**: kies *Lakpatroon opslaan als BMP* en laad dat bestand in de driver, als die een eigen overlay of watermerk aankan.

### Evolis-driver op Linux

Pak het archief van Evolis uit en installeer het pakket erin (Ubuntu 20.04 of nieuwer). Sluit de printer pas aan na het herstarten:

```
sudo apt update
sudo apt install ./evolisprinterdriver2_*.deb
sudo reboot
```

Evolis Premium Suite 2 is voor OxIDentity niet nodig. Meldt `apt` dat het pakket beschadigd is, dan is de download afgebroken; `gzip -t <archief>` laat dat ook zien.

## Chipkaarten

| Kaart | Lezen | NFC-inhoud schrijven | Blokken en sleutels |
|---|---|---|---|
| MIFARE Classic 1K/4K | ja | ja | ja |
| MIFARE Mini | ja | nee | ja |
| Ultralight, NTAG21x | ja | ja | nee |
| DESFire, NTAG 424 en andere ISO 14443-4 | ja | ja, als de kaart al een NDEF-gebied heeft | nee |

Coderen gebeurt met een losse lezer, of met een encoder in de printer als die als PC/SC-lezer zichtbaar is en de kaart al op de encoder ligt. Eerst coderen en dan printen is handig: het chipnummer is daarna beschikbaar als `{_uid}`.

Zonder lezer uitproberen: start met `OXID_SIM=1`, dan verschijnt er een gesimuleerde kaart.

### Flipper Zero (.nfc-bestanden)

Een Flipper Zero is geen pc-lezer: de computer kan er geen kaarten mee uitlezen of beschrijven. Wel wisselt OxIDentity kaarten met de Flipper uit via `.nfc`-bestanden. Bij *Chip*, onder *Flipper Zero*:

- **Bestand openen** — toont een `.nfc`-bestand dat je met de Flipper hebt gescand (type, serienummer, NFC-inhoud en blokken).
- **NFC-inhoud opslaan** — schrijft de NFC-inhoud van je ontwerp weg als `.nfc`-bestand. Kopieer dat naar de Flipper (`/ext/nfc`) en schrijf het daar naar een kaart.

Op de opdrachtregel: `oxidentity-cli flipper lees kaart.nfc` toont een bestand, `oxidentity-cli flipper ndef ontwerp.roest kaart.nfc` maakt er een uit een ontwerp.

### Opstartscherm

Bij het starten verschijnt meteen een laadscherm met het logo van OxIDentity, zodat de app nooit lijkt vast te lopen terwijl de lettertypen laden. Die laden intussen op de achtergrond.

### Coderen na het printen

Op het printscherm staat onder *Kaarten* de optie **Na het printen meteen de chip coderen** en een knop **Chip coderen…**. Die brengt u naar het chipscherm met dezelfde kaarten aangevinkt. Het werkt met elke kaartprinter, en met zowel MIFARE als NTAG.

Bij het uitlezen laat OxIDentity zien **welk type** kaart het is (MIFARE Classic 1K/4K, NTAG/Ultralight, enzovoort) en of de kaart **schrijfbaar** is. Blokken schrijven kan alleen op MIFARE Classic; NFC-inhoud (een link of tekst) gaat op allebei. Gebruikt de kaart bekende sleutels, dan verschijnt daar een kleine, onopvallende aanwijzing.

### Een gekraakte kaart weer bruikbaar maken

Een tweedehands of gekraakte MIFARE Classic-kaart heeft vaak eigen sleutels, waardoor u er niet meer op kunt schrijven. Bij *Chip*, onder *Een gekraakte kaart weer bruikbaar maken*, zet OxIDentity de fabriekssleutel `FFFFFFFFFFFF` terug op elke sector waarvan u de sleutel kent (vul die in bij *Eigen sleutel* of in het chipprogramma). De gegevens kunt u laten staan, op nul zetten of met willekeurige bytes overschrijven. Sectoren waarvoor geen sleutel past, blijven ongemoeid en worden genoemd; die moet u eerst kraken (OxIDentity doet dat niet).

Met een *magic card* (gen1a of gen2) kunt u ook een nieuw serienummer schrijven. Op een gewone kaart kan dat niet; die weigert het blok met het serienummer. Doe dit alleen met uw eigen kaarten.

Voor een lezer als de **ACR122U** op Linux houdt het installatiescript de kernelmodule `pn533_usb` vrij, zodat PC/SC de lezer ziet.

## BadgeMaker importeren

Ondersteund: `.bm`, `.bc`, `.xml`, `.zip` en onversleutelde `.cci`. Het formaat is niet openbaar. De importer zoekt daarom zelf naar onderdelen met een positie en een herkenbaar type, en meldt wat niet is overgenomen. Controleer het resultaat altijd.

- Versleutelde bestanden kunnen niet worden gelezen. Sla het ontwerp in BadgeMaker op als XML of exporteer het als zip.
- Gegevens uit een Access-database gaan via Excel of CSV.
- Lukt een bestand niet? `oxidentity-cli inspect bestand.bm` toont de opbouw zonder persoonsgegevens.

## Velden

| Schrijf | Resultaat |
|---|---|
| `{Naam}` | waarde uit de kolom Naam |
| `{Naam\|upper}` | hoofdletters; ook `lower`, `initial` en `initials` |
| `{Binary\|binary}` | elke byte binair, in regels van 31 tekens met `<` |
| `{_nr:4}` | volgnummer, bijvoorbeeld 0007 |
| `{_date}` of `{_date:%Y}` | datum van vandaag |
| `{_uid}` | chipnummer |

## Opbouw

| Map | Inhoud |
|---|---|
| `crates/lang` | Nederlands en Engels |
| `crates/core` | model, bestandsformaat, tekenen, import |
| `crates/nfc` | kaarten en lezers, met simulator |
| `crates/print` | Windows GDI en CUPS |
| `crates/app` | programma en `oxidentity-cli` |

Een project is één `.roest`-bestand met één of meer sjablonen, elk met het ontwerp, de personen, hun foto's en wat er geprint is. Nieuwe projecten komen standaard in de map `OxIDentity` in uw documenten; bestanden die u elders bewaart verschijnen ook op het startscherm zolang ze bij de laatste acht horen. Maak zelf reservekopieën van die map, en bedenk dat er persoonsgegevens in staan.

"Geprint" betekent dat de kaart naar de printer is gestuurd. Is een kaart mislukt, markeer hem dan bij *Gegevens* als niet geprint. Leest u een nieuwe versie van de Excel-lijst in, dan blijft dit bewaard bij iedereen van wie de gegevens gelijk zijn gebleven. PDF- en PNG-bestanden, en printen met `oxidentity-cli`, tellen niet mee.

Ontwerpen worden opgeslagen als `.roest`. Bestanden met de oude extensie `.kevcard` blijven te openen.

De lettertypen Lato, JetBrains Mono en Wallpoet vallen onder de SIL Open Font License (`assets/fonts/OFL*.txt`). OxIDentity staat los van cardPresso, BadgeMaker en de genoemde printermerken.

## Licentie

MIT — zie [LICENSE](LICENSE).
