#!/usr/bin/env python3
"""Exercise the Linux simulator's music queue with synthetic Jellyfin and remote input."""
import argparse
from contextlib import ExitStack
from http.server import ThreadingHTTPServer
import json
import os
from pathlib import Path
from threading import Event
import subprocess
import time
from urllib.parse import parse_qs, urlparse

import mock_jf
from sim_player_pointer import start_server, stop_simulator

MUSIC_ID = "7" * 32
PLAYLISTS_ID = "1" * 32
EPISODE_ID = "3" * 32
NO_ART_EPISODE_ID = "2" * 32
TRACK_COUNT = 75
# Focus row IDs as emitted by screens/music.rs.
FOCUS_BAND = 1 << 30
NOW_PLAYING, STOP, TRANSPORT, PREVIOUS, NEXT, SHUFFLE, REPEAT, APPEND = range(FOCUS_BAND - 1, FOCUS_BAND - 9, -1)


def track_id(index):
    return f"{1800 + index:032x}"


def make_flac(out, frequency, duration):
    subprocess.run([
        "ffmpeg", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
        f"sine=frequency={frequency}:sample_rate=44100:duration={duration}",
        "-c:a", "flac", str(out),
    ], check=True, timeout=15)
    return out.read_bytes()


def make_backdrop(out, color):
    subprocess.run([
        "ffmpeg", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
        f"color=c={color}:s=420x236", "-frames:v", "1", "-threads", "1", str(out),
    ], check=True, timeout=15)
    return out.read_bytes()


def music_handler(regular, short, requested, offsets, opened_sections, artwork, images, favorite_pages, mixes, album_pages, artist_pages, suggestion_requests, reports, unblock_report, music_queries, song_queries, fail_whole_library, invalid_streams, favorite_changes):
    views = [*mock_jf.VIEWS,
             mock_jf.item(MUSIC_ID, "CollectionFolder", "Fixture Music", CollectionType="music"),
             mock_jf.item(PLAYLISTS_ID, "CollectionFolder", "Playlists", CollectionType="playlists", ImageTags={})]
    tracks = [mock_jf.item(track_id(i), "Audio", f"Fixture Song {i + 1:02}",
                           Album="Fixture Album", AlbumId="6" * 32, AlbumPrimaryImageTag="tag1",
                           Artists=["Fixture Artist"], AlbumArtist="Fixture Artist", IndexNumber=i + 1,
                           ParentIndexNumber=1, RunTimeTicks=25_000_000 if i == 1 else 800_000_000)
              for i in range(TRACK_COUNT)]
    favorite_movies = [mock_jf.CATALOG[1], *[
        mock_jf.item(f"{i + 512:032x}", "Movie", f"Favorite Movie {i:02}", ImageTags={})
        for i in range(1, 75)
    ]]
    album = mock_jf.item("6" * 32, "MusicAlbum", "Fixture Album", AlbumArtist="Fixture Artist", PrimaryImageAspectRatio=0.67, ProductionYear=2026)
    albums = [album, *[
        mock_jf.item(f"{4096 + i:032x}", "MusicAlbum", f"Fixture Album {i + 1:02}",
                     AlbumArtist="Fixture Artist", ImageTags={})
        for i in range(1, 64)
    ]]
    artist = mock_jf.item("7" * 32, "MusicArtist", "Fixture Artist")
    second_artist = mock_jf.item("a7" * 16, "MusicArtist", "Second Artist", ImageTags={})
    genres = [
        mock_jf.item("a8" * 16, "MusicGenre", "Instrumental"),
        mock_jf.item("a9" * 16, "MusicGenre", "Jazz", ImageTags={}),
    ]
    audio_playlist = mock_jf.item("8" * 32, "Playlist", "Fixture Playlist", MediaType="Audio")
    track_ids = {track["Id"] for track in tracks}
    song_favorites = set()
    resume = dict(mock_jf.CATALOG[1], UserData={"PlaybackPositionTicks": 1_800_000_000},
                  BackdropImageTags=["resume-backdrop"])
    next_up = [
        mock_jf.item(EPISODE_ID, "Episode", "s15151515", SeriesName="s44444444",
                     SeriesId=mock_jf.SHOW_ID, SeriesThumbImageTag="series-thumb",
                     IndexNumber=2, ParentIndexNumber=1),
        mock_jf.item(NO_ART_EPISODE_ID, "Episode", "s16161616", SeriesName="s55555555",
                     ImageTags={}, IndexNumber=1, ParentIndexNumber=2),
    ]

    class MusicJellyfin(mock_jf.Handler):
        def log_message(self, fmt, *args):
            pass

        def do_POST(self):
            url = urlparse(self.path)
            path = url.path
            if path == f"/UserFavoriteItems/{album['Id']}":
                assert parse_qs(url.query)["userId"] == [mock_jf.USER_ID]
                if fail_whole_library.is_set():
                    return self._send(503, b"{}")
                favorite_changes.append(True)
                return self._send(200, mock_jf.json_bytes({"IsFavorite": True}))
            if path.startswith("/UserFavoriteItems/") and path.rsplit("/", 1)[-1] in track_ids:
                assert parse_qs(url.query)["userId"] == [mock_jf.USER_ID]
                song_favorites.add(path.rsplit("/", 1)[-1])
                return self._send(200, mock_jf.json_bytes({"IsFavorite": True}))
            if not path.startswith("/Sessions/Playing"):
                return super().do_POST()
            body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", "0"))))
            if body.get("ItemId", "").replace("-", "") not in track_ids:
                return self._send(204, b"")
            auth = self.headers.get("Authorization", self.headers.get("X-Emby-Authorization", ""))
            assert mock_jf.TOKEN in auth, "audio reports use the same signed-in Jellyfin viewer"
            reports.append((path, body))
            if len(reports) == 1:
                # The renderer and PCM worker must progress while the server is withholding
                # its first playback report response.
                assert unblock_report.wait(timeout=12), "report response was never released"
            return self._send(204, b"")

        def do_DELETE(self):
            url = urlparse(self.path)
            if url.path == f"/UserFavoriteItems/{album['Id']}":
                assert parse_qs(url.query)["userId"] == [mock_jf.USER_ID]
                if fail_whole_library.is_set():
                    return self._send(503, b"{}")
                favorite_changes.append(False)
                return self._send(200, mock_jf.json_bytes({"IsFavorite": False}))
            if url.path.startswith("/UserFavoriteItems/") and url.path.rsplit("/", 1)[-1] in track_ids:
                assert parse_qs(url.query)["userId"] == [mock_jf.USER_ID]
                song_favorites.discard(url.path.rsplit("/", 1)[-1])
                return self._send(200, mock_jf.json_bytes({"IsFavorite": False}))
            return self._send(404, b"{}")

        def do_GET(self):
            url = urlparse(self.path)
            q = parse_qs(url.query)
            if url.path == "/UserItems/Resume":
                return self._send(200, mock_jf.json_bytes({"Items": [resume], "TotalRecordCount": 1}))
            if url.path == "/Shows/NextUp":
                return self._send(200, mock_jf.json_bytes({"Items": next_up, "TotalRecordCount": len(next_up)}))
            if url.path in artwork:
                images.add(url.path)
                return self._send(200, artwork[url.path], "image/jpeg")
            if url.path.startswith("/Audio/") and url.path.endswith("/stream"):
                item = url.path.split("/")[2]
                if q.get("static") != ["true"] or q.get("ApiKey") != [mock_jf.TOKEN]:
                    return self._send(400, b"{}")
                if item not in track_ids:
                    invalid_streams.append(item)
                    return self._send(404, b"{}")
                data = short if item == track_id(1) else regular
                if header := self.headers.get("Range"):
                    start = int(header.removeprefix("bytes=").split("-")[0])
                    if start >= len(data):
                        return self._send(416, b"")
                    self.send_response(206)
                    self.send_header("Content-Type", "audio/flac")
                    self.send_header("Content-Length", str(len(data) - start))
                    self.send_header("Content-Range", f"bytes {start}-{len(data)-1}/{len(data)}")
                    self.end_headers()
                    try:
                        self.wfile.write(data[start:])
                    except (BrokenPipeError, ConnectionResetError):
                        pass
                    return
                requested.append(item)
                return self._send(200, data, "audio/flac")
            if url.path == f"/Playlists/{audio_playlist['Id']}/Users/{mock_jf.USER_ID}":
                return self._send(200, mock_jf.json_bytes({"UserId": mock_jf.USER_ID, "CanEdit": True}))
            if url.path == f"/Items/{audio_playlist['Id']}":
                assert q["userId"] == [mock_jf.USER_ID], q
                return self._send(200, mock_jf.json_bytes({**audio_playlist, "Genres": ["Instrumental"], "UserData": {"IsFavorite": True}}))
            if url.path.startswith("/Items/") and url.path.rsplit("/", 1)[-1] in track_ids:
                assert q["userId"] == [mock_jf.USER_ID], q
                item = next(row for row in tracks if row["Id"] == url.path.rsplit("/", 1)[-1])
                return self._send(200, mock_jf.json_bytes({**item, "UserData": {"IsFavorite": item["Id"] in song_favorites}}))
            if url.path == f"/Items/{album['Id']}":
                assert q["userId"] == [mock_jf.USER_ID], q
                detail = {**album, "Genres": ["Instrumental"], "UserData": {"IsFavorite": favorite_changes[-1] if favorite_changes else True}}
                return self._send(200, mock_jf.json_bytes(detail))
            if url.path == f"/Items/{album['Id']}/InstantMix":
                assert q["userId"] == [mock_jf.USER_ID] and q["Limit"] == ["200"]
                if fail_whole_library.is_set():
                    return self._send(503, b"{}")
                return self._send(200, mock_jf.json_bytes({"Items": [tracks[2], tracks[0]]}))
            if url.path == f"/Items/{track_id(0)}/InstantMix":
                assert q.get("userId") == [mock_jf.USER_ID]
                assert q.get("Limit") == ["200"]
                mixes.append(track_id(0))
                return self._send(200, mock_jf.json_bytes({"Items": [tracks[2], tracks[0]]}))
            if url.path in ("/Items", "/Items/Latest") and q.get("ParentId") == [MUSIC_ID] and (
                    q.get("IncludeItemTypes") == ["Audio"]) and (url.path == "/Items/Latest" or q.get("SortBy") in (["DatePlayed"], ["PlayCount"])):
                assert q["userId"] == [mock_jf.USER_ID] and q["IncludeItemTypes"] == ["Audio"], q
                if url.path == "/Items/Latest":
                    assert q["GroupItems"] == ["true"], q
                    suggestion_requests.append("latest")
                    return self._send(200, mock_jf.json_bytes([album, tracks[0]]))
                assert q["Recursive"] == ["true"] and q["Filters"] == ["IsPlayed"], q
                mode = q["SortBy"][0]
                suggestion_requests.append(mode)
                if mode == "PlayCount" and suggestion_requests.count(mode) == 1:
                    return self._send(503, b"{}")
                stopped = any(path.endswith("/Stopped") for path, _ in reports)
                items = [tracks[2], tracks[0]] if stopped else [tracks[0]]
                return self._send(200, mock_jf.json_bytes({"Items": items}))
            if url.path == "/Items" and q.get("SortBy") == ["IsFavoriteOrLiked,Random"]:
                assert q.get("UserId") == [mock_jf.USER_ID], q
                return self._send(200, mock_jf.json_bytes({"Items": []}))
            if q.get("SearchTerm") == ["Fixture"] and url.path in ("/Artists", "/Items", "/Persons"):
                assert "ParentId" not in q and q.get("UserId") == [mock_jf.USER_ID], q
                assert q["Recursive"] == ["true"] and q["Limit"] == ["800"], q
                if url.path == "/Items":
                    assert set(q["IncludeItemTypes"][0].split(",")) >= {"Playlist", "MusicAlbum", "Audio", "Movie"}, q
                    matches = [audio_playlist, album, *tracks]
                elif url.path == "/Artists":
                    matches = [mock_jf.item("8" * 32, "MusicArtist", "Fixture Artist")]
                else:
                    matches = []
                music_queries.append(url.path)
                return self._send(200, mock_jf.json_bytes({"Items": matches, "TotalRecordCount": len(matches)}))
            if url.path == "/Items/Filters":
                base = {"userId": [mock_jf.USER_ID], "ParentId": [MUSIC_ID]}
                assert q in (base, dict(base, IncludeItemTypes=["MusicAlbum"]), dict(base, IncludeItemTypes=["Audio"])), q
                return self._send(200, mock_jf.json_bytes({
                    "Genres": ["Jazz", "Instrumental"], "OfficialRatings": ["PG"],
                    "Tags": ["A & B"], "Years": [2026],
                }))
            if (url.path == "/Items" and q.get("ParentId") == [MUSIC_ID]
                    and q.get("IncludeItemTypes") == ["MusicAlbum"]
                    and not any(key in q for key in ("ArtistIds", "AlbumArtistIds", "GenreIds"))):
                start = int(q["StartIndex"][0])
                limit = int(q["Limit"][0])
                album_pages.append(q)
                matching = [album] if q.get("Filters") == ["IsFavorite"] else albums
                if "Genres" in q:
                    matching = [row for row in matching if row is album and "Instrumental" in q["Genres"][0].split("|")]
                if q.get("NameLessThan") == ["A"]:
                    matching = []
                if q.get("NameStartsWith"):
                    matching = [row for row in matching if row["Name"].startswith(q["NameStartsWith"][0])]
                if q.get("SortOrder") == ["Descending"]:
                    matching = list(reversed(matching))
                return self._send(200, mock_jf.json_bytes({
                    "Items": matching[start:start + limit], "TotalRecordCount": len(matching), "StartIndex": start,
                }))
            if (url.path in ("/Items", "/Artists") and q.get("Filters") == ["IsFavorite"]
                    and q.get("ParentId") != [MUSIC_ID]):
                assert q.get("userId") == [mock_jf.USER_ID]
                kind = "MusicArtist" if url.path == "/Artists" else q["IncludeItemTypes"][0]
                if kind == "Season":
                    return self._send(503, b"{}")
                if kind == "Playlist":
                    assert q.get("MediaTypes") == ["Audio"]
                favorites = {
                    "Movie": favorite_movies, "Series": [mock_jf.CATALOG[2]], "MusicArtist": [artist],
                    "MusicAlbum": [album], "Playlist": [audio_playlist], "Audio": tracks,
                }.get(kind, [])
                start = int(q["StartIndex"][0])
                limit = int(q["Limit"][0])
                if kind in ("Movie", "Audio"):
                    favorite_pages.append((kind, start, limit, q.get("EnableTotalRecordCount")))
                return self._send(200, mock_jf.json_bytes({
                    "Items": favorites[start:start + limit], "TotalRecordCount": len(favorites), "StartIndex": start,
                }))
            if url.path in ("/Artists", "/Artists/AlbumArtists", "/MusicGenres") and q.get("ParentId") == [MUSIC_ID]:
                assert q["userId"] == [mock_jf.USER_ID], q
                assert q["StartIndex"] == ["0"], q
                rows = genres if url.path == "/MusicGenres" else [artist, second_artist]
                if url.path != "/MusicGenres":
                    artist_pages.append((url.path, q))
                    if q.get("NameLessThan") == ["A"]:
                        rows = []
                    if q.get("NameStartsWith"):
                        rows = [row for row in rows if row["Name"].startswith(q["NameStartsWith"][0])]
                    if q.get("Filters") == ["IsFavorite"]:
                        rows = [row for row in rows if row is artist]
                    if "Genres" in q:
                        rows = [row for row in rows if row is artist and "Instrumental" in q["Genres"][0].split("|")]
                return self._send(200, mock_jf.json_bytes({"Items": rows, "TotalRecordCount": len(rows)}))
            if url.path == "/Items" and q.get("IncludeItemTypes") == ["Playlist"] and "MediaTypes" in q:
                assert q["MediaTypes"] == ["Audio"] and q["userId"] == [mock_jf.USER_ID]
                return self._send(200, mock_jf.json_bytes({"Items": [audio_playlist], "TotalRecordCount": 1}))
            if url.path == "/Items" and any(key in q for key in ("ArtistIds", "AlbumArtistIds", "GenreIds")):
                if q.get("ParentId"):
                    assert q["ParentId"] == [MUSIC_ID], q
                    album_pages.append(q)
                return self._send(200, mock_jf.json_bytes({"Items": [album], "TotalRecordCount": 1}))
            if url.path == f'/Playlists/{audio_playlist["Id"]}/Items':
                return self._send(200, mock_jf.json_bytes({"Items": [tracks[2], tracks[0]], "TotalRecordCount": 2}))
            if url.path == "/Items" and q.get("ParentId") in ([MUSIC_ID], [album["Id"]]) and q.get("IncludeItemTypes") == ["Audio"]:
                matching = tracks
                if q.get("ParentId") == [MUSIC_ID]:
                    song_queries.append(q)
                    if fail_whole_library.is_set():
                        return self._send(503, b"{}")
                    assert q["SortBy"] in (["Album,SortName"], ["Name"]), q
                    if q.get("Genres") == ["Jazz"]:
                        matching = []
                    if q["SortOrder"] == ["Descending"]:
                        matching = list(reversed(matching))
                start = int(q["StartIndex"][0])
                limit = int(q["Limit"][0])
                offsets.append(start)
                return self._send(200, mock_jf.json_bytes({
                    "Items": matching[start:start + limit], "TotalRecordCount": len(matching), "StartIndex": start,
                }))
            if url.path == "/UserViews":
                return self._send(200, mock_jf.json_bytes({"Items": views, "TotalRecordCount": len(views)}))
            if url.path == "/Items" and q.get("ParentId") == [mock_jf.HOME_VIDEOS_ID]:
                opened_sections.append(mock_jf.HOME_VIDEOS_ID)
            return super().do_GET()

    return MusicJellyfin


def exercise(binary, out):
    runtime = out / "runtime"
    runtime.mkdir(parents=True)
    regular = make_flac(out / "original.flac", 440, 80)
    short = make_flac(out / "short.flac", 550, 2.5)
    requested, offsets, opened_sections, favorite_pages, mixes, album_pages, artist_pages, suggestion_requests, reports, music_queries, song_queries = ([] for _ in range(11))
    unblock_report = Event()
    fail_whole_library = Event()
    invalid_streams = []
    favorite_changes = []
    album_art = f"/Items/{'6' * 32}/Images/Primary"
    artwork = {
        album_art: make_backdrop(out / "album.jpg", "purple"),
        f"/Items/{mock_jf.MOVIE_ID}/Images/Backdrop": make_backdrop(out / "resume.jpg", "teal"),
        f"/Items/{mock_jf.SHOW_ID}/Images/Thumb": make_backdrop(out / "next.jpg", "navy"),
    }
    images = set()
    with ExitStack() as stack:
        handler = music_handler(regular, short, requested, offsets, opened_sections, artwork, images,
                                favorite_pages, mixes, album_pages, artist_pages, suggestion_requests, reports, unblock_report, music_queries, song_queries, fail_whole_library, invalid_streams, favorite_changes)
        port = start_server(stack, ThreadingHTTPServer(("127.0.0.1", 0), handler))
        (runtime / "jellyfin.json").write_text(json.dumps({
            "version": 1, "server": f"http://127.0.0.1:{port}", "token": mock_jf.TOKEN,
            "user_id": mock_jf.USER_ID, "user_name": "Fixture Listener", "server_id": mock_jf.SERVER_ID,
            "server_name": "Fixture Server", "server_version": "10.11.0",
        }))
        (runtime / "telemetry.json").write_text('{"asked_version":4,"errors":false,"usage":false}\n')
        (runtime / "nativejelly-focus").touch()
        sim_log = stack.enter_context((out / "sim.log").open("w"))
        sim = subprocess.Popen([str(binary.resolve()), "127.0.0.1", str(port)],
                               stdout=sim_log, stderr=subprocess.STDOUT,
                               env={**os.environ, "NJ_RUNTIME_DIR": str(runtime.resolve()),
                                    "NJ_APP_DIR": str(Path("pkg").resolve()), "NJ_WIN": "1920x1080",
                                    "SDL_AUDIODRIVER": "dummy"})
        stack.callback(stop_simulator, sim)
        event_log = runtime / "nativejelly-events.log"

        def lines():
            return event_log.read_text().splitlines() if event_log.exists() else []

        def focus():
            for line in reversed(lines()):
                if line.startswith("focus route="):
                    return dict(field.split("=", 1) for field in line.split()[1:] if "=" in field)
            return {}

        def wait_for(description, check):
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline:
                if sim.poll() is not None:
                    raise RuntimeError(f"simulator exited ({sim.returncode}) while waiting for {description}")
                if check():
                    return
                time.sleep(0.05)
            raise RuntimeError(f"timed out waiting for {description}; focus={focus()}, "
                               f"tracks={requested}, offsets={offsets}")

        def expect(**expected):
            def matches():
                current = focus()
                return all(current.get(field) == str(value) for field, value in expected.items())
            wait_for(expected, matches)

        fifo_path = runtime / "nativejelly-remote"
        wait_for("Home and remote input", lambda: fifo_path.exists() and any("hubs: landed" in line for line in lines()))
        fifo = os.open(fifo_path, os.O_RDWR | os.O_NONBLOCK)
        stack.callback(os.close, fifo)

        def send(key):
            os.write(fifo, (key + " ").encode())
            # The focus log can update while the screen still gates a repeat tap.
            # Space distinct remote presses as in the original device-style replay.
            time.sleep(0.65)

        tab_base = 0x4000_0000 - 32

        def focus_album_tab():
            # The wide library tab strip scrolls. Its leftmost visible tab can be a
            # different category, so use the remote to reach the actual Albums key.
            send("ck:500,59")
            wait_for("visible music tab", lambda: any(focus().get("key", "").endswith(f":{tab_base + i}") for i in range(7)))
            for _ in range(6):
                if focus().get("key", "").endswith(f":{tab_base}"):
                    break
                send("left")
            wait_for("Albums tab", lambda: focus().get("key", "").endswith(f":{tab_base}"))

        def move_to_column(wanted):
            current = int(focus()["col"])
            assert current >= 0
            for _ in range(abs(wanted - current)):
                send("right" if wanted > current else "left")
            expect(route="home", col=wanted)

        expect(route="home", row=0, col=0)
        send("down")
        expect(route="home", row=1, col=0)
        send("down")
        expect(route="home", row=2, col=0)
        wait_for("resume backdrop and inherited series thumb", lambda: artwork.keys() - {album_art} <= images)
        send("right")
        expect(route="home", row=2, col=1)
        send("left")
        expect(route="home", row=2, col=0)
        send("up")
        expect(route="home", row=1, col=0)
        send("up")
        expect(route="home", row=0, col=0)
        send("up")
        expect(route="home", header="home")
        send("down")
        expect(route="home", row=0)
        move_to_column(2)
        send("ok")
        expect(route="library")
        wait_for("the selected home-video library", lambda: bool(opened_sections))
        send("back")
        if focus().get("route") == "library":
            send("back")
        expect(route="home", row=0, col=2)
        send("right")
        expect(route="home", row=0, col=3)
        send("ok")
        expect(route="music", page="albums", rows=60, busy="false", press=0)
        wait_for("the first album's square grid artwork", lambda: album_art in images)
        # Navigate across the library tabs to the account control using the remote.
        focus_album_tab()
        for _ in range(8):
            send("right")
        account_key = 0x4000_0000 - 35
        wait_for("the music library account icon", lambda: focus().get("key", "").endswith(f":{account_key}"))
        send("ok")
        expect(route="user_preferences", page="Root")
        send("back")
        wait_for("account menu restores the library header focus",
                 lambda: focus().get("acct") != "1" and focus().get("key", "").endswith(f":{account_key}"))
        # The stock music-library Search icon opens the shared signed-account search.
        send("left")
        search_key = 0x4000_0000 - 36
        wait_for("the library search button", lambda: focus().get("key", "").endswith(f":{search_key}"))
        send("ok")
        expect(route="global_search", editing="false", busy="false")
        send("ok")
        expect(route="global_search", editing="true")
        send("txt:Fixture")
        send("ok")
        expect(route="global_search", shelves=4, rows=TRACK_COUNT+3, busy="false", editing="false")
        assert set(music_queries) == {"/Items", "/Artists", "/Persons"}
        send("down")
        send("ok")
        expect(route="music", page="playlist-songs", rows=2, busy="false", press=0)
        send("back")
        expect(route="global_search", shelves=4, rows=TRACK_COUNT+3, busy="false")
        send("down")
        send("down")
        send("ok")
        expect(route="music", page="album-songs", rows=60, busy="false", press=0, album_detail=1)
        send("back")
        expect(route="global_search", shelves=4, rows=TRACK_COUNT+3, busy="false")
        send("back")
        expect(page="albums")
        wait_for("search restores focus to its library button", lambda: focus().get("key", "").endswith(f":{search_key}"))
        # The album view choice is independent of the artist views. Both the remote
        # and pointer open the same album from the selected layout.
        send("ck:1005,245")
        send("up")
        send("ok")
        expect(page="albums", artist_view=0)
        send("ck:200,365")
        expect(route="music", page="album-songs", rows=60, busy="false", press=0)
        send("back")
        expect(page="albums", artist_view=0)
        send("ck:1005,245")
        send("down")
        send("down")
        send("ok")
        expect(page="albums", artist_view=2)
        send("ck:195,527")
        expect(route="music", page="album-songs", rows=60, busy="false", press=0)
        send("back")
        expect(page="albums", artist_view=2)
        send("ck:1005,245")
        send("up")
        send("ok")
        expect(page="albums", artist_view=1)
        send("ck:195,527")
        expect(route="music", page="album-songs", rows=60, busy="false", press=0)
        send("back")
        expect(route="music", page="albums", rows=60, selected=3, press=0)
        send("right")
        expect(selected=4)
        for row in range(1, 10):
            send("down")
            expect(page="albums", selected=4 + 6 * row)
        # Stock page size 100 keeps the 64 albums on one page. Approaching the
        # bounded 60-item network batch prefetches the four remaining albums;
        # the next grid-row navigation keeps the selected column and identity.
        send("down")
        expect(page="albums", rows=64, selected=64, busy="false", page_start=0, page_size=100)
        # Sort by album artist through the visible toolbar. Use Back from an open menu
        # and verify it restores the sort control without leaving the library.
        tools = 0x4000_0000 - 128
        send("ck:1096,245")
        wait_for("the sort menu's selected row", lambda: focus().get("key", "").endswith(f":{tools + 32}"))
        send("back")
        wait_for("focus restored to the sort button", lambda: focus().get("key", "").endswith(f":{tools}"))
        send("ok")
        send("down")
        send("ok")
        expect(page="albums", rows=60, busy="false")
        wait_for("album artist ordering", lambda: album_pages[-1].get("SortBy") == ["AlbumArtist,SortName"])
        send("ck:1096,245")
        send("ck:1010,734")
        expect(page="albums", rows=60, busy="false")
        wait_for("descending order", lambda: album_pages[-1].get("SortOrder") == ["Descending"])
        send("ck:1187,245")
        filters = 0x4000_0000 - 0x0080_0000
        wait_for("the general filter heading", lambda: focus().get("key", "").endswith(f":{filters}"))
        send("ok")
        send("down")
        send("ok")
        expect(page="albums", rows=1, busy="false")
        send("down")
        send("ok")  # Expand Genres.
        send("down")
        send("ok")  # Select Instrumental.
        wait_for("the selected genre", lambda: album_pages[-1].get("Genres") == ["Instrumental"])
        send("down")
        send("ok")  # Add Jazz as an alternative.
        wait_for("multiple genres", lambda: album_pages[-1].get("Genres") == ["Instrumental|Jazz"])
        send("ck:981,613")  # Expand Parental ratings.
        send("ck:981,699")
        wait_for("the selected rating", lambda: album_pages[-1].get("OfficialRatings") == ["PG"])
        send("ck:981,750")  # Expand the partially visible Tags heading.
        send("down")  # Scroll to its choice, using the same focus geometry.
        send("ok")
        wait_for("the selected tag", lambda: album_pages[-1].get("Tags") == ["A & B"])
        send("down")
        send("ok")  # Expand Years.
        send("down")
        send("ok")  # Select a year near the bottom of the scrolling dialog.
        wait_for("the selected year", lambda: album_pages[-1].get("Years") == ["2026"])
        send("back")
        wait_for("focus restored to the filter button", lambda: focus().get("key", "").endswith(f":{tools + 1}"))
        send("ck:1879,352")
        expect(page="albums", rows=0, busy="false")
        assert album_pages[-1].get("NameLessThan") == ["A"]
        send("ck:1879,514")
        expect(page="albums", rows=1, busy="false")
        query = album_pages[-1]
        assert query["NameStartsWith"] == ["F"]
        assert query["Filters"] == ["IsFavorite"]
        assert query["Genres"] == ["Instrumental|Jazz"] and query["OfficialRatings"] == ["PG"]
        assert query["Tags"] == ["A & B"] and query["Years"] == ["2026"]
        assert query["SortBy"] == ["AlbumArtist,SortName"] and query["SortOrder"] == ["Descending"]
        assert query["StartIndex"] == ["0"] and query["userId"] == [mock_jf.USER_ID]
        # The artwork grids share the library's remote group. Navigate across a row and
        # verify that each card still opens its specific library-bound catalog route.
        focus_album_tab()
        send("right")
        send("right")
        send("ok")
        expect(page="album-artists", rows=2, busy="false")
        send("down")  # Artist filter toolbar.
        send("down")
        send("right")
        expect(page="album-artists", selected=4)
        send("ok")
        expect(page="filtered-albums", rows=1, busy="false")
        assert album_pages[-1]["AlbumArtistIds"] == ["a7" * 16]
        send("back")
        expect(page="album-artists", selected=4)
        send("up")
        send("up")
        send("right")
        send("ok")
        expect(page="artists", rows=2, busy="false", artist_view=1)
        send("ck:961,245")  # The view action sheet opens on the selected Poster option.
        wait_for("poster view choice", lambda: focus().get("key", "").endswith(f":{tools + 33}"))
        send("up")
        send("ok")
        expect(page="artists", artist_view=0)
        send("down")
        send("down")  # List mode changes vertical navigation to the next artist.
        expect(page="artists", selected=4)
        send("ok")
        expect(page="filtered-albums", rows=1, busy="false")
        assert album_pages[-1]["ArtistIds"] == ["a7" * 16]
        send("back")
        expect(page="artists", selected=4, artist_view=0)
        send("ck:961,245")
        send("ck:960,617")  # Poster Card.
        expect(page="artists", artist_view=2)
        send("ck:500,360")
        expect(page="filtered-albums", rows=1, busy="false")
        assert album_pages[-1]["ArtistIds"] == ["a7" * 16]
        send("back")
        expect(page="artists", selected=4)
        # Select F via the right-hand rail, then narrow the results to Favorites.
        send("ck:1879,514")
        expect(page="artists", rows=1, busy="false")
        path, query = artist_pages[-1]
        assert path == "/Artists" and query["NameStartsWith"] == ["F"]
        send("ck:1051,245")
        wait_for("artist filter dialog", lambda: focus().get("key", "").endswith(f":{filters}"))
        send("ok")
        send("down")
        send("ok")
        wait_for("artist favorite query", lambda: artist_pages[-1][1].get("Filters") == ["IsFavorite"])
        send("down")
        send("ok")  # Expand Genres.
        send("down")
        send("ok")  # Select Instrumental.
        wait_for("artist genre query", lambda: artist_pages[-1][1].get("Genres") == ["Instrumental"])
        send("back")
        wait_for("artist filter focus restored", lambda: focus().get("key", "").endswith(f":{tools + 1}"))
        send("up")
        send("left")
        send("ok")
        expect(page="album-artists", rows=2, busy="false", artist_view=1)
        assert artist_pages[-1][0] == "/Artists/AlbumArtists"
        assert not any(key in artist_pages[-1][1] for key in ("Filters", "NameStartsWith", "Genres"))
        send("right")
        send("ok")
        expect(page="artists", rows=1, busy="false", artist_view=2)
        assert artist_pages[-1][1]["NameStartsWith"] == ["F"]
        assert artist_pages[-1][1]["Filters"] == ["IsFavorite"]
        assert artist_pages[-1][1]["Genres"] == ["Instrumental"]
        send("right")
        send("ok")
        expect(page="playlists", rows=1, busy="false")
        send("down")
        send("ok")
        expect(page="playlist-songs", rows=2, busy="false")
        send("back")
        expect(page="playlists")
        send("up")
        send("right")
        send("right")
        send("ok")
        expect(page="genres", rows=2, busy="false")
        send("down")
        send("right")
        send("ok")
        expect(page="filtered-albums", rows=1, busy="false")
        assert album_pages[-1]["GenreIds"] == ["a9" * 16]
        send("back")
        expect(page="genres", selected=4)

        # Select Suggestions from the music tabs. Album cards use the existing album route.
        focus_album_tab()
        send("right")
        send("ok")
        expect(page="suggestions")
        wait_for("all three suggestions sources", lambda: set(suggestion_requests) == {"latest", "DatePlayed", "PlayCount"})
        suggestion_base = 0x4000_0000 - 0x0100_0000
        shelf_stride = 1 << 20
        frequent_first = suggestion_base + 2 * shelf_stride
        frequent_retry = frequent_first + shelf_stride - 1
        send("down")
        wait_for("latest music focus", lambda: focus().get("key", "").endswith(f":{suggestion_base}"))
        send("ok")
        expect(page="album-songs", rows=60, busy="false")
        send("back")
        expect(page="suggestions")
        wait_for("album card restores focus", lambda: focus().get("key", "").endswith(f":{suggestion_base}"))
        send("down")
        wait_for("recently played focus", lambda: focus().get("key", "").endswith(f":{suggestion_base + shelf_stride}"))
        send("down")
        wait_for("failed frequently played shelf can be retried", lambda: focus().get("key", "").endswith(f":{frequent_retry}"))
        send("ok")
        wait_for("retry only the failed source", lambda: suggestion_requests.count("PlayCount") == 2)
        assert suggestion_requests.count("DatePlayed") == suggestion_requests.count("latest") == 1
        for _ in range(3):
            send("down")
        wait_for("frequently played focus", lambda: focus().get("key", "").endswith(f":{frequent_first}"))
        send("ok")
        expect(page="now-playing", audio="playing")
        assert mixes == [track_id(0)] and requested == [track_id(2)]
        wait_for("the first audio start report", lambda: bool(reports))
        wait_for("audio continues while the start response is held",
                 lambda: focus().get("page") == "now-playing" and int(focus()["audio_ms"]) >= 500)
        unblock_report.set()
        start_path, start_body = reports[0]
        assert start_path == "/Sessions/Playing" and start_body["ItemId"].replace("-", "") == track_id(2)
        assert start_body["PlayMethod"] == "DirectPlay" and start_body["CanSeek"]
        queue_report = start_body["NowPlayingQueue"]
        assert [row["Id"].replace("-", "") for row in queue_report] == [track_id(2), track_id(0)]
        assert start_body["PlaylistItemId"] == queue_report[0]["PlaylistItemId"]
        assert queue_report[0]["PlaylistItemId"] != queue_report[1]["PlaylistItemId"]
        assert start_body["RepeatMode"] == "RepeatNone" and start_body["PlaybackOrder"] == "Default"
        send("stop")  # Stop closes the fullscreen player and restores the shelf.
        expect(page="suggestions")
        wait_for("player restores the frequently played card", lambda: focus().get("key", "").endswith(f":{frequent_first}"))
        wait_for("audio stop report", lambda: any(path.endswith("/Stopped") for path, _ in reports))
        stop_body = next(body for path, body in reports if path.endswith("/Stopped"))
        assert stop_body["PlaySessionId"] == start_body["PlaySessionId"]
        assert stop_body["MediaSourceId"] == start_body["ItemId"]
        assert stop_body["PositionTicks"] >= start_body["PositionTicks"] > 0
        wait_for("both history shelves refreshed after stop", lambda:
                 suggestion_requests.count("DatePlayed") == 2 and suggestion_requests.count("PlayCount") == 3)
        assert suggestion_requests.count("latest") == 1, "playback does not refresh recently added music"
        # A newly played song went into the first column. The previously focused song
        # keeps its key as it moves right and can still be reached in both directions.
        send("left")
        wait_for("new track inserted left of the focused song",
                 lambda: focus().get("key", "").endswith(f":{frequent_first + 1}"))
        send("right")
        wait_for("previously focused song kept its identity",
                 lambda: focus().get("key", "").endswith(f":{frequent_first}"))
        mixes.clear()
        requested.clear()
        send("ck:49,43")
        expect(route="home", row=0, col=3)
        send("right")
        expect(route="home", row=0, col=4)
        send("ok")
        expect(route="playlists")
        send("back")
        expect(route="home", row=0, col=4)
        send("back")
        expect(route="home", hf=-2)

        send("right")
        expect(route="home", hf=-3)
        send("ok")
        # A failed Season request must preserve the successfully fetched favorite shelves.
        expect(route="home", favorites=1, favorite_rows=6)
        send("down")
        expect(route="home", favorites=1, row=0, col=3)
        move_to_column(0)
        assert ("Movie", 0, 21, ["false"]) in favorite_pages
        send("ok")
        expect(route="detail")
        send("back")
        expect(route="home", favorites=1, row=0, col=0)
        send("up")
        send("ok")
        expect(route="collection")
        wait_for("the first favorites grid page", lambda: ("Movie", 0, 60, ["true"]) in favorite_pages)
        expect(route="collection", loaded=60, index=0)
        for _ in range(10):
            send("down")
        wait_for("the second favorites grid page", lambda: ("Movie", 60, 60, ["true"]) in favorite_pages)
        expect(route="collection", loaded=75, index=60)
        send("back")
        expect(route="home", favorites=1)
        send("ok")
        expect(route="collection")
        send("back")
        expect(route="home", favorites=1)
        send("back")
        expect(route="home", hf=-3, favorites=1)
        send("down")
        expect(route="home", favorites=1, row=0, col=3)
        move_to_column(0)
        send("down")
        expect(route="home", favorites=1, row=1, col=0)
        for index, page in ((2, "playlist-songs"), (3, "filtered-albums"), (4, "album-songs")):
            send("down")
            expect(route="home", favorites=1, row=index, col=0)
            send("ok")
            expect(route="music", page=page, busy="false")
            send("back")
            expect(route="home", favorites=1, row=index, col=0)
        send("down")
        expect(route="home", favorites=1, row=-1)
        send("ok")
        expect(route="music", page="favorite-songs", rows=60, busy="false", selected=3)
        send("back")
        expect(route="home", favorites=1, row=-1)
        send("down")
        expect(route="home", favorites=1, row=5, col=0)
        send("ok")
        expect(route="music", page="now-playing", audio="playing", queue="1/2")
        assert mixes == [track_id(0)]
        assert requested == [track_id(2)], "play the mix's first original without opening the seed early"
        send("stop")
        expect(route="home", favorites=1, row=5, col=0)
        requested.clear()
        send("back")
        expect(route="home", hf=-3, favorites=1)
        send("left")
        expect(route="home", hf=-2, favorites=1)
        send("ok")
        wait_for("normal Home publication", lambda: "favorites" not in focus())

        for button in ("favorites", "menu", "search", "account"):
            send("right")
            expect(route="home", header=button)
        send("ok")
        expect(route="user_preferences", page="Root")
        send("back")
        expect(route="home", header="account")
        send("left")
        expect(route="home", header="search")
        send("ok")
        expect(route="global_search")
        send("back")
        if focus().get("route") == "global_search":
            send("back")
        expect(route="home", header="search")
        send("left")
        expect(route="home", header="menu")
        send("ok")
        expect(route="home", navmenu=1)
        for _ in range(5):
            send("down")
        send("ok")
        expect(route="music", page="libraries", rows=1, busy="false", selected=3, press=0)
        send("ok")
        expect(page="albums", rows=1, busy="false", press=0)
        # Closing and opening the library loads the prior category settings from the active account.
        query = album_pages[-1]
        assert query["SortBy"] == ["AlbumArtist,SortName"] and query["SortOrder"] == ["Descending"]
        assert query["NameStartsWith"] == ["F"] and query["Filters"] == ["IsFavorite"]
        assert query["Genres"] == ["Instrumental|Jazz"] and query["OfficialRatings"] == ["PG"]
        assert query["Tags"] == ["A & B"] and query["Years"] == ["2026"]

        def retained_music_preferences():
            # Steerable installs use their own runtime session file or the Jellyfin fallback.
            for name in ("state/session.json", "auth.json", "jellyfin.json"):
                try:
                    value = json.loads((runtime / name).read_text())
                    if name == "state/session.json":
                        value = json.loads(value["state"]["Data"]["payload"])
                except (OSError, ValueError, KeyError, TypeError):
                    continue
                roster = value.get("jellyfin", value.get("extensions", {}).get("jellyfin", value))
                for entry in roster.get("music_browse", []):
                    if entry.get("library") == MUSIC_ID:
                        return entry.get("preferences")
            return None

        wait_for("music preferences persisted to the runtime session", lambda: retained_music_preferences() is not None)
        saved = retained_music_preferences()
        assert saved["artist_views"][2] == "PosterCard"
        assert saved["queries"][2]["favorites"] and saved["queries"][2]["initial"] == {"Letter": "F"}
        assert saved["queries"][0]["sort"] == "Artist" and saved["queries"][0]["descending"]
        # A pointer can select the tab, and the same hit target participates in remote navigation.
        focus_album_tab()
        for index in range(1, 6):
            send("right")
            wait_for(f"music tab {index}", lambda: focus().get("key", "").endswith(f":{tab_base + index}"))
            if index == 3:
                send("ok")
                expect(page="artists", rows=1, busy="false", artist_view=2)
                assert artist_pages[-1][1]["NameStartsWith"] == ["F"]
                assert artist_pages[-1][1]["Filters"] == ["IsFavorite"]
        send("ok")
        expect(page="songs", rows=60, busy="false", selected=3, press=0)
        assert song_queries[-1]["SortBy"] == ["Album,SortName"]
        send("down")
        wait_for("song shuffle control", lambda: focus().get("key", "").endswith(f":{tools - 1}"))
        send("right")
        wait_for("song sort control", lambda: focus().get("key", "").endswith(f":{tools}"))
        send("ok")
        wait_for("song sort option", lambda: focus().get("key", "").endswith(f":{tools + 32}"))
        send("ok")  # Track Name.
        wait_for("song title order", lambda: song_queries[-1]["SortBy"] == ["Name"])
        send("ok")
        send("ck:960,872")  # Descending.
        wait_for("descending song title order", lambda: song_queries[-1]["SortOrder"] == ["Descending"])
        send("ok")
        send("ck:960,829")  # Ascending.
        wait_for("ascending song title order", lambda: song_queries[-1]["SortOrder"] == ["Ascending"])
        send("right")
        send("ok")
        wait_for("song filter dialog", lambda: focus().get("key", "").endswith(f":{filters}"))
        send("down")
        send("ok")  # Expand Genres.
        send("down")
        send("ok")  # Instrumental.
        wait_for("library-scoped song genre", lambda: song_queries[-1].get("Genres") == ["Instrumental"])
        send("back")
        wait_for("song filter focus restored", lambda: focus().get("key", "").endswith(f":{tools + 1}"))
        expect(page="songs", rows=60, busy="false")
        wait_for("song sort and filters persisted", lambda: retained_music_preferences().get("songs", {}).get("sort") == "SongName")
        send("down")
        wait_for("first song below the tabs", lambda: focus().get("key", "").endswith(":3"))
        send("right")
        expect(page="song-info", selected=TRANSPORT, press=0)
        send("back")
        expect(page="songs", selected=3)
        send("ok")
        expect(page="now-playing", selected=TRANSPORT, audio="playing", queue=f"1/{TRACK_COUNT}")
        wait_for("both song pages and the original FLAC request", lambda: any(query["StartIndex"] == ["60"] for query in song_queries) and requested == [track_id(0)])
        assert song_queries[-1]["SortBy"] == ["Name"] and song_queries[-1]["SortOrder"] == ["Ascending"]
        assert song_queries[-1]["Genres"] == ["Instrumental"]
        wait_for("fresh song report", lambda: reports[-1][0] == "/Sessions/Playing")
        song_session = reports[-1][1]["PlaySessionId"]
        assert song_session != start_body["PlaySessionId"]

        for key, phase in (("pause", "paused"), ("pause", "paused"),
                           ("play", "playing"), ("play", "playing"),
                           ("playpause", "paused"), ("playpause", "playing")):
            send(key)
            expect(page="now-playing", selected=TRANSPORT, audio=phase)
        wait_for("audio pause and resume reports",
                 lambda: {body["IsPaused"] for path, body in reports
                          if path.endswith("/Progress") and body["PlaySessionId"] == song_session} == {True, False})
        send("up")
        expect(page="now-playing", selected=2, audio="playing")
        send("down")
        expect(page="now-playing", selected=TRANSPORT, audio="playing")
        send("ck:612,522")
        expect(page="now-playing", selected=TRANSPORT, audio="paused")
        send("ck:612,522")
        expect(page="now-playing", selected=TRANSPORT, audio="playing")
        send("left")
        expect(selected=PREVIOUS)
        for control in (TRANSPORT, STOP, NEXT):
            send("right")
            expect(selected=control)
        send("ok")
        expect(page="now-playing", audio="playing", queue=f"2/{TRACK_COUNT}")
        expect(page="now-playing", audio="playing", queue=f"3/{TRACK_COUNT}")
        if requested != [track_id(index) for index in range(3)]:
            raise RuntimeError(f"expected original FLAC streams in album order, got {requested}")

        queue_base = 0x0010_0000
        send("down")
        wait_for("the playing row in the ordered queue", lambda: focus().get("key", "").endswith(f":{queue_base + 2}"))
        for _ in range(6):
            send("down")
        wait_for("the queue row beyond the initial viewport", lambda: focus().get("key", "").endswith(f":{queue_base + 8}"))
        for _ in range(9):
            send("up")
        expect(selected=NEXT)
        send("right")
        expect(selected=0x40000000 - 21)
        send("right")
        expect(selected=0x40000000 - 19, song_favorite="false")
        send("ok")
        expect(song_favorite="true", song_favorite_pending="false")
        send("ok")
        expect(song_favorite="false", song_favorite_pending="false")
        send("right")
        expect(selected=0x40000000 - 23)
        send("right")
        expect(selected=SHUFFLE)
        send("ok")
        expect(shuffle="true", press=0)
        send("right")
        expect(selected=REPEAT)
        for repeat in ("All", "One"):
            send("ok")
            expect(repeat=repeat, press=0)
        before_back = int(focus()["audio_ms"])
        send("back")
        expect(page="songs", selected=3)
        send("right")
        expect(page="song-info", selected=TRANSPORT)
        send("down")
        expect(selected=APPEND)
        send("ok")
        expect(selected=APPEND, press=0)
        for page in ("songs", "libraries"):
            send("back")
            expect(page=page)
        send("up")
        expect(selected=NOW_PLAYING)
        send("ok")
        expect(page="now-playing", audio="playing", queue=f"3/{TRACK_COUNT + 1}", shuffle="true", repeat="One")
        wait_for("the reopened player clock", lambda: int(focus().get("audio_ms", 0)) > before_back)
        if len(requested) != 3:
            raise RuntimeError("reopening the fullscreen controls did not preserve the playing session")
        send("down")
        wait_for("the playing row in the visible queue", lambda: focus().get("key", "").endswith(f":{queue_base + 2}"))
        send("up")
        send("up")
        wait_for("the first row in the playing queue", lambda: focus().get("key", "").endswith(f":{queue_base}"))
        send("ok")
        expect(page="now-playing", audio="playing", queue=f"1/{TRACK_COUNT + 1}")
        wait_for("the selected queue row's original stream", lambda: len(requested) == 4 and requested[-1] == track_id(0))
        elapsed = int(focus()["audio_ms"])
        send("ck:158,59")
        expect(route="home", header="home")
        for button in ("favorites", "menu"):
            send("right")
            expect(route="home", header=button)
        send("ok")
        expect(route="home", navmenu=1)
        for _ in range(5):
            send("down")
        send("ok")
        expect(route="music", page="libraries", rows=1, busy="false")
        if focus().get("selected") != str(NOW_PLAYING):
            send("up")
        expect(selected=NOW_PLAYING)
        send("ok")
        expect(page="now-playing", audio="playing", queue=f"1/{TRACK_COUNT + 1}")
        wait_for("background playback after Home", lambda: int(focus().get("audio_ms", 0)) > elapsed)
        assert len(requested) == 4
        send("stop")
        expect(page="libraries", selected=3, press=0)
        send("ok")
        expect(page="albums", busy="false")
        focus_album_tab()
        for _ in range(5):
            send("right")
        send("ok")
        expect(page="songs", rows=60, busy="false")
        send("ck:1021,245")
        send("ck:960,663")  # Random sort, with the retained genre filter.
        expect(page="songs", rows=TRACK_COUNT, busy="false")
        wait_for("persisted random sort", lambda: retained_music_preferences().get("songs", {}).get("sort") == "SongRandom")
        send("down")
        send("ok")
        expect(page="now-playing", audio="playing", queue=f"1/{TRACK_COUNT}")
        send("back")
        expect(page="songs", rows=TRACK_COUNT)
        send("ck:930,245")
        expect(page="now-playing", audio="playing", queue=f"1/{TRACK_COUNT}", shuffle="true")
        assert song_queries[-1]["SortBy"] == ["Album,SortName"] and "Genres" not in song_queries[-1]
        send("stop")
        expect(page="songs", rows=TRACK_COUNT)
        # Albums Play All and Shuffle operate on the entire collection, independent
        # of its album filter. A failed queue fetch must never stream the library ID.
        focus_album_tab()
        send("ok")
        expect(page="albums", busy="false")
        send("ck:1096,245")
        send("ck:960,590")  # Random album ordering retains the current album filters.
        expect(page="albums", rows=1, busy="false")
        wait_for("persisted random album sort", lambda: retained_music_preferences()["queries"][0].get("sort") == "AlbumRandom")
        assert album_pages[-1]["SortBy"] == ["SortName"] and album_pages[-1]["Filters"] == ["IsFavorite"]
        before = len(requested)
        fail_whole_library.set()
        send("ck:824,245")
        expect(page="now-playing", audio="failed")
        assert len(requested) == before and not invalid_streams
        fail_whole_library.clear()
        send("play")  # Reissue the whole-library request.
        expect(page="now-playing", audio="playing", queue=f"1/{TRACK_COUNT}", shuffle="false")
        wait_for("Play All original track", lambda: len(requested) > before and requested[before] == track_id(0))
        assert song_queries[-1]["SortBy"] == ["Album,SortName"] and "Genres" not in song_queries[-1]
        send("stop")
        expect(page="albums", busy="false")
        send("ck:915,245")
        expect(page="now-playing", audio="playing", queue=f"1/{TRACK_COUNT}", shuffle="true")
        assert song_queries[-1]["StartIndex"] == ["60"] and "Genres" not in song_queries[-1]
        send("stop")
        expect(page="albums", busy="false")
        assert not invalid_streams
        # The album detail has the ordered native track list. Right opens the
        # existing metadata page, while OK or a pointer click starts that album queue.
        send("ck:195,527")
        expect(page="album-songs", rows=60, busy="false", album_detail=1, selected=TRANSPORT)
        send("down")
        expect(page="album-songs", selected=3)
        send("right")
        expect(page="song-info", selected=TRANSPORT)
        send("back")
        expect(page="album-songs", selected=3)
        send("ck:800,675")
        expect(page="now-playing", audio="playing", queue=f"2/{TRACK_COUNT}")
        send("stop")
        expect(page="album-songs", selected=4)
        fail_whole_library.set()
        before = len(requested)
        send("ck:767,342")
        expect(page="now-playing", audio="failed")
        assert len(requested) == before and not invalid_streams
        fail_whole_library.clear()
        send("play")
        expect(page="now-playing", audio="playing", queue="1/2")
        wait_for("the album Instant Mix opens its first original track", lambda: len(requested) > before and requested[before] == track_id(2))
        send("stop")
        expect(page="album-songs", busy="false")
        send("ck:863,342")
        expect(page="now-playing", audio="playing", queue=f"1/{TRACK_COUNT}", shuffle="true")
        send("stop")
        expect(page="album-songs", busy="false", favorite="true")
        assert not invalid_streams
        send("ck:959,342")
        expect(page="album-songs", favorite="false", favorite_pending="false")
        wait_for("the album favorite is removed on the server", lambda: favorite_changes == [False])
        fail_whole_library.set()
        send("ck:959,342")
        expect(page="album-songs", favorite="false", favorite_pending="false")
        assert favorite_changes == [False]
        fail_whole_library.clear()
        send("ck:959,342")
        expect(page="album-songs", favorite="true", favorite_pending="false")
        assert favorite_changes == [False, True]
        print("PASS: original FLAC, queue paging, remote transport, automatic advance, shuffle, repeat, Back and Stop, stable random sorting, whole-library Play All and Shuffle with retry, and native album detail with Instant Mix, Shuffle and favorite mutation")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sim", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    exercise(args.sim, args.output)
