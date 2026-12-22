# JellyNative

Deutsch | [English](README.md)

<img src="assets/jellynative-mark.png" width="104" alt="JellyNative-Quallenlogo">

JellyNative ist ein eigenständiger, inoffizieller Jellyfin-Client für LG-Fernseher mit webOS. Die in Rust entwickelte Anwendung verwendet eine GPU-beschleunigte Benutzeroberfläche und die native, hardwarebeschleunigte Videowiedergabe des Fernsehers.

Das zentrale Entwicklungsziel ist ein möglichst nahtloser Umstieg vom offiziellen Jellyfin-TV-Client zu JellyNative. Die vertraute Optik, die Bildschirmaufteilung, Menüstruktur und Bedienlogik des Originals dienen als Designvorlage, damit sich bestehende Jellyfin-Nutzer sofort zurechtfinden. JellyNative orientiert sich bewusst an der Bedienoberfläche des offiziellen Clients statt an der anderer Custom-Clients.

## Funktionen

- Startseite, Favoriten, Suche, Filme, Serien, Musikbibliothek und Live TV
- Fernbedienungssteuerung mit einzeilig scrollbaren Bibliotheksmenüs
- Native Videowiedergabe mit HDR10 und Dolby Vision auf kompatibler Hardware
- Audio- und Untertitelauswahl, Fortsetzen und Wiedergabewarteschlangen
- Original-FLAC-Wiedergabe als PCM mit automatischem Vollbild-Musikplayer, Shuffle, Wiederholung und Hintergrundwiedergabe
- Deutsche und englische Benutzeroberfläche, eigene App- und Speicheridentitäten sowie keine externe Telemetrie im Release

## Einblicke in die Oberfläche

Die folgenden Aufnahmen stammen von einem echten LG OLED B4 mit JellyNative-1.0-Releasekandidaten und einer isolierten Bibliothek mit eigens erzeugten Testmedien.

### Startseite

![Startseite mit Film- und Musikbibliotheken und zuletzt hinzugefügten Alben](docs/jellynative-screenshots/home.jpg)

### Musikbibliothek und Navigation

![Musikbibliothek mit horizontal scrollbarer Menüleiste und sichtbarem Genres-Reiter](docs/jellynative-screenshots/music-library.jpg)

### Vollbild-Musikplayer

![Vollbild-Musikplayer mit Albumcover, Wiedergabesteuerung und Titelliste](docs/jellynative-screenshots/music-player.jpg)

### Videoplayer

![Nativer Videoplayer bei einem Testfilm mit Zeitleiste und Wiedergabesteuerung](docs/jellynative-screenshots/video-zoom.jpg)

### Jellyfin-Anmeldung

Die neue Servereingabe und Anmeldung aus JellyNative 1.1.0, aufgenommen auf dem echten B4 mit einem isolierten Jellyfin-Testserver.

![Manuelle Servereingabe mit Hinweis zum Standardport](docs/jellynative-screenshots/login-server.jpg)

![Zentrierte Anmeldung im Jellyfin-Stil für den Testserver](docs/jellynative-screenshots/login-fixture.jpg)

## Installation

1. Lade das ARM-IPK und die zugehörige Datei `ipk.sha256` aus dem [aktuellen stabilen Release](https://github.com/DanielSeim/jellynative/releases/latest) herunter.
2. Prüfe die SHA-256-Prüfsumme und installiere das Paket mit dem webOS Dev Manager oder der webOS-CLI.
3. Öffne JellyNative auf deinem Fernseher und verbinde die App mit deinem Jellyfin-Server.

Die [Installationsanleitung](docs/jellynative-install.md) beschreibt die Voraussetzungen, die Prüfsummenprüfung und die nachgewiesenen Geräteergebnisse. Der LG OLED B4 mit webOS 10.2.2 wurde auf echter Hardware geprüft. Eine Installation ohne Root über den normalen Developer Mode, Rollback und weitere Gerätemodelle sind noch nicht physisch verifiziert.

Original-FLAC wird ohne verlustbehaftete Ersatzkonvertierung an den nativen Audiomixer übergeben. Die weitere Audioausgabe hängt von der Konfiguration des Fernsehers ab. Bei einem Stillstand der Firmware während schneller Videowiedergabe kann JellyNative zur normalen Geschwindigkeit zurückkehren.

## Entwicklung und Lizenz

- [Roadmap](ROADMAP.md) und [Implementierungsplan](docs/jellynative-implementation.md)
- [Release-Audit 1.0.0](docs/release-audits/v1.0.0.md)
- [Build-Anleitung](docs/building.md) und [Pull Requests](https://github.com/DanielSeim/jellynative/pulls)
- [Lizenz GPL-3.0-or-later](LICENSE), [Drittanbieter-Lizenzen](THIRD-PARTY-NOTICES.md) und [Mitwirkende](docs/credits.md)

JellyNative basiert auf den Open-Source-Projekten [Native Jelly](https://github.com/sostk/native-jelly) von sostk und [PlxNative](https://github.com/GLinnik21/plx-native) von Gleb Linnik.
