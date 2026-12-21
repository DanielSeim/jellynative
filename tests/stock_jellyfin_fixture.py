import argparse
import hashlib
import json
import os
import secrets
import subprocess
import tempfile
import time
import urllib.parse
import urllib.request
from pathlib import Path


def ff(*args):
    subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", *map(str, args)], check=True)


def generate_media(media):
    music = media / "music" / "Fixture Artist" / "Fixture Album"
    show = media / "shows" / "Fixture Show" / "Season 01"
    movies = media / "movies"
    for path in (music, show, movies):
        path.mkdir(parents=True)

    feature = movies / "Fixture Aurora (2026)"
    feature.mkdir()
    video = feature / "Fixture Aurora (2026).mp4"
    ff(
        "-f", "lavfi", "-i", "testsrc2=s=640x360:r=24:d=42",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=42",
        "-f", "lavfi", "-i", "sine=frequency=660:sample_rate=48000:duration=42",
        "-map", "0:v", "-map", "1:a", "-map", "2:a", "-c:v", "libx264", "-threads", "2",
        "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac",
        "-ac:a:0", "2", "-metadata:s:a:0", "language=eng", "-metadata:s:a:1", "language=deu",
        "-movflags", "+faststart", video,
    )
    for lang, caption in (("en", "JellyNative English subtitle"), ("de", "JellyNative deutscher Untertitel")):
        (feature / f"{video.stem}.{lang}.srt").write_text(
            f"1\n00:00:02,000 --> 00:00:39,000\n{caption}\n", encoding="utf-8"
        )
    ff("-f", "lavfi", "-i", "testsrc2=s=300x450", "-frames:v", "1", feature / "poster.jpg")
    (feature / "movie.nfo").write_text("<movie><title>Fixture Aurora</title><genre>Drama</genre><year>2026</year></movie>\n")
    second = movies / "Fixture Rapids (2026)"
    second.mkdir()
    os.link(video, second / "Fixture Rapids (2026).mp4")
    os.link(feature / "poster.jpg", second / "poster.jpg")
    (second / "movie.nfo").write_text("<movie><title>Fixture Rapids</title><genre>Adventure</genre><year>2026</year></movie>\n")
    os.link(video, show / "Fixture Show S01E01.mp4")
    (show.parent / "tvshow.nfo").write_text("<tvshow><title>Fixture Show</title></tvshow>\n")

    for i in range(1, 64):
        duration = {1: 24, 2: 6, 3: 16}.get(i, 1)
        rate, channels, bits = (96_000, 2, 24) if i == 1 else (44_100, 1, 16)
        song = music / f"{i:02} Fixture Song.flac"
        waveform = (
            f"aevalsrc=0.1*sin(2*PI*440*t)|0.1*sin(2*PI*660*t):s={rate}:d={duration}"
            if i == 1 else f"sine=frequency={330+i*110}:sample_rate={rate}:duration={duration}"
        )
        ff("-f", "lavfi", "-i", waveform, "-ac", channels,
           "-sample_fmt", "s32" if bits == 24 else "s16", "-bits_per_raw_sample", bits,
           "-metadata", f"title=Fixture Song {i:02}", "-metadata", "album=Fixture Album", "-metadata", "artist=Fixture Artist",
           "-metadata", "album_artist=Fixture Artist", "-metadata", f"track={i}", "-metadata", "genre=Instrumental",
           "-c:a", "flac", song)
        if i in (1, 2):
            probe = json.loads(subprocess.check_output([
                "ffprobe", "-v", "error", "-select_streams", "a:0", "-show_entries",
                "stream=codec_name,sample_rate,channels,bits_per_raw_sample", "-of", "json", song,
            ]))["streams"][0]
            if probe != {"codec_name": "flac", "sample_rate": str(rate), "channels": channels,
                         "bits_per_raw_sample": str(bits)}:
                raise RuntimeError(f"Unexpected audio properties for {song.name}: {probe}")
    books = media / "books" / "Fixture Book"
    books.mkdir(parents=True)
    ff("-f", "lavfi", "-i", "sine=frequency=220:sample_rate=16000:duration=840",
       "-metadata", "title=Fixture Book", "-metadata", "artist=Narration Test",
       "-c:a", "flac", books / "Fixture Book.flac")
    os.link(feature / "poster.jpg", music / "cover.jpg")
    with (media / "SHA256SUMS").open("w", encoding="utf-8") as checksums:
        for path in sorted(media.rglob("*")):
            if path.is_file() and path.name != "SHA256SUMS":
                with path.open("rb") as stream:
                    checksum = hashlib.file_digest(stream, "sha256").hexdigest()
                print(f"{checksum}  {path.relative_to(media).as_posix()}", file=checksums)


def write_media(destination):
    """Publish the fixture tree only after generation and checksum creation succeed."""
    destination = destination.parent.resolve() / destination.name
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(f"Fixture destination already exists: {destination}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".jellynative-fixture-", dir=destination.parent) as temp:
        media = Path(temp) / "media"
        generate_media(media)
        media.rename(destination)


def run_contract(root, env_path):
    media = root / "media"
    for path in (root / "config", root / "cache"):
        path.mkdir(parents=True, exist_ok=True)
    write_media(media)
    music = media / "music" / "Fixture Artist" / "Fixture Album"

    port = 18197
    url = f"http://127.0.0.1:{port}"
    user = "FixtureViewer"
    password = secrets.token_urlsafe(24)
    print(f"::add-mask::{password}")
    auth = 'MediaBrowser Client="JellyNative Contract", Device="Hosted Fixture", DeviceId="jellynative-stock-fixture", Version="1.0"'
    container = "jellynative-stock-server"
    subprocess.run(["docker", "run", "--rm", "-d", "--name", container, "-p", f"127.0.0.1:{port}:8096",
                    "-v", f"{root / 'config'}:/config", "-v", f"{root / 'cache'}:/cache",
                    "-v", f"{media}:/media:ro", "ghcr.io/jellyfin/jellyfin:10.11.11@sha256:45f648c382a0c8b552582fcea40e95cb17c5d475473a891cba0eb7523fb92112"], check=True)

    def request(path, method="GET", body=None, token=None):
        headers = {"Accept": "application/json", "Authorization": auth}
        if token:
            headers["Authorization"] += f', Token="{token}"'
        if body is not None:
            headers["Content-Type"] = "application/json"
        endpoint = urllib.request.Request(url + path, data=json.dumps(body).encode() if body is not None else None,
                                          headers=headers, method=method)
        with urllib.request.urlopen(endpoint, timeout=10) as result:
            if result.status == 204:
                return None
            return json.load(result)

    def wait_for(check, reason, timeout=100):
        expires = time.monotonic() + timeout
        while time.monotonic() < expires:
            try:
                result = check()
                if result:
                    return result
            except (OSError, json.JSONDecodeError):
                pass
            time.sleep(2)
        raise RuntimeError(reason)

    def field(obj, name):
        return next((value for key, value in obj.items() if key.casefold() == name.casefold()), None)

    def system_ready():
        reply = request("/System/Info/Public")
        if "Version" not in reply:
            print(f"Waiting for official Jellyfin system info; response keys: {sorted(reply)}", flush=True)
        return reply if field(reply, "Version") else None

    initial = wait_for(system_ready, "Jellyfin did not return public version information")
    assert field(initial, "Version") == "10.11.11"
    wait_for(lambda: request("/Startup/Configuration"), "Jellyfin did not finish starting the startup wizard")
    request("/Startup/Configuration", "POST", {"ServerName": "Fixture Server", "UICulture": "en-US",
            "MetadataCountryCode": "US", "PreferredMetadataLanguage": "en"})
    request("/Startup/User")
    request("/Startup/User", "POST", {"Name": user, "Password": password})
    request("/Startup/Complete", "POST")
    info = request("/System/Info/Public")
    assert field(info, "StartupWizardCompleted")
    signed = request("/Users/AuthenticateByName", "POST", {"Username": user, "Pw": password})
    token = field(signed, "AccessToken")
    libraries = [
        ("Fixture Movies", "movies", "/media/movies", ("Movie",)),
        ("Fixture Series", "tvshows", "/media/shows", ("Series", "Season", "Episode")),
        ("Fixture Music", "music", "/media/music", ("MusicArtist", "MusicAlbum", "Audio")),
        ("Fixture Books", "books", "/media/books", ("Book", "AudioBook")),
    ]
    for name, kind, path, item_types in libraries:
        query = urllib.parse.urlencode({"name": name, "collectionType": kind, "paths": path, "refreshLibrary": "false"})
        # Jellyfin 10.11 stores remote provider configuration on TypeOptions, not LibraryOptions.
        request("/Library/VirtualFolders?" + query, "POST", {"LibraryOptions": {
            "EnableRealtimeMonitor": False, "SaveLocalMetadata": False,
            "TypeOptions": [{"Type": item_type, "MetadataFetchers": [], "ImageFetchers": []}
                            for item_type in item_types],
        }}, token=token)

    def scan_task():
        tasks = request("/ScheduledTasks", token=token)
        return next((task for task in tasks if field(task, "Key") == "RefreshLibrary"), None)

    initial_scan = scan_task() or {}
    initial_end = field(field(initial_scan, "LastExecutionResult") or {}, "EndTimeUtc")
    request("/Library/Refresh", "POST", token=token)

    def counts():
        kinds = [("Movie", 2), ("Series", 1), ("Episode", 1), ("Audio", 63), ("AudioBook", 1)]
        return all(field(request(f"/Items?recursive=true&includeItemTypes={kind}&limit=1",
                           token=token), "TotalRecordCount") == total for kind, total in kinds)

    # Hosted runners can take longer than the ordinary HTTP readiness wait to
    # index the 63 audio tracks and generated video sources. Keep the exact
    # assertions while allowing a bounded four minutes for indexing.
    wait_for(counts, "the official server did not index every fixture", timeout=240)
    # A queued RefreshLibrary task can still report Idle before it starts. Wait
    # for a new successful execution, including the metadata commit.
    def library_scan_complete():
        scan = scan_task() or {}
        result = field(scan, "LastExecutionResult") or {}
        end = field(result, "EndTimeUtc")
        return (field(scan, "State") == "Idle" and field(result, "Status") == "Completed"
                and end is not None and end != initial_end)

    wait_for(library_scan_complete, "the requested official Jellyfin library scan did not complete", timeout=240)
    user_id = field(field(signed, "User"), "Id")

    def indexed_facets():
        views = field(request("/UserViews?" + urllib.parse.urlencode({"userId": user_id}), token=token), "Items")
        by_name = {field(view, "Name"): field(view, "Id") for view in views}
        for name, kind, endpoint, expected in [
            ("Fixture Movies", "Movie", "/Genres", {"Drama", "Adventure"}),
            ("Fixture Music", "Audio", "/MusicGenres", {"Instrumental"}),
        ]:
            parent = by_name.get(name)
            if not parent:
                return False
            query = urllib.parse.urlencode({"UserId": user_id, "ParentId": parent,
                                           "IncludeItemTypes": kind, "Recursive": "true"})
            rows = field(request(endpoint + "?" + query, token=token), "Items")
            if {field(row, "Name") for row in rows} != expected:
                return False
        return True

    wait_for(indexed_facets, "the official server did not commit the fixture genre facets", timeout=120)
    for kind in ("Movie", "Series"):
        rows = field(request(f"/Items?recursive=true&includeItemTypes={kind}&limit=1", token=token), "Items")
        item_id = field(rows[0], "Id")
        request(f"/UserFavoriteItems/{item_id}?userId={user_id}", "POST", token=token)
    songs = field(request("/Items?recursive=true&includeItemTypes=Audio&sortBy=SortName", token=token), "Items")
    song_ids = [field(song, "Id") for song in songs]
    assert len(song_ids) == 63 and all(song_ids)
    playlist = request("/Playlists", "POST", {"Name": "Fixture Playlist", "Ids": [song_ids[1], song_ids[0]],
                       "UserId": field(field(signed, "User"), "Id"), "MediaType": "Audio", "IsPublic": False},
                       token=token)
    favorites = [field(playlist, "Id"), song_ids[0], song_ids[2]]
    for endpoint in ("/Artists?limit=1", "/Items?recursive=true&includeItemTypes=MusicAlbum&limit=1"):
        rows = wait_for(lambda: field(request(endpoint, token=token), "Items"),
                        f"the official server did not finish indexing {endpoint}")
        favorites.append(field(rows[0], "Id"))
    assert all(favorites)
    for item_id in favorites:
        request(f"/UserFavoriteItems/{item_id}?userId={user_id}", "POST", token=token)
    print("Official Jellyfin 10.11.11 indexed two movies, one show, one episode and 63 audio tracks.")
    print("Created a private test playlist in reverse album order.")
    with env_path.open("a") as out:
        for key, value in {"JF_URL": url, "JF_USER": user, "JF_PASS": password, "NJ_STOCK_FIXTURE": "1"}.items():
            out.write(f"{key}={value}\n")
        out.write(f"NJ_RUNTIME_DIR={root / 'runtime'}\n")
        out.write(f"NJ_STOCK_FIXTURE_ALBUM={music}\n")
    (root / 'runtime').mkdir()


def main():
    parser = argparse.ArgumentParser(description="Generate the Jellyfin acceptance library or run the CI fixture.")
    parser.add_argument("--media-only", type=Path, metavar="DIRECTORY",
                        help="write synthetic media and SHA256SUMS to a new directory")
    args = parser.parse_args()
    if args.media_only is not None:
        try:
            write_media(args.media_only)
        except FileExistsError as error:
            parser.error(str(error))
        print(f"Generated the Jellyfin acceptance library in {args.media_only}.")
    else:
        run_contract(Path(os.environ["RUNNER_TEMP"]) / "stock-jellyfin", Path(os.environ["GITHUB_ENV"]))


if __name__ == "__main__":
    main()
