#!/usr/bin/env python3
"""Check, index and install a portable documentation tree."""

from __future__ import annotations

import argparse
from collections import Counter
from dataclasses import dataclass
from html import unescape
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib
import unicodedata
from urllib.parse import unquote

# Embedded so the installed script can run without a presets directory.
DEFAULTS = r'''
docs_dir = "docs"
archive_dir = "archive"
max_page_lines = 45
max_fence_lines = 15
max_bullets = 5
index_start = "<!-- index:start -->"
index_end = "<!-- index:end -->"
ticket_group_headers = ["Block", "Tickets"]
empty_links = "-"
ticket_title = '^([A-Z][A-Z0-9]*(?:-[A-Za-z0-9]+)*) · .+$'
reciprocal = [["rule", "Resolved by", "sheet", "Resolves"], ["sheet", "Tickets", "ticket", "Implements"]]
code_roots = ["."]
code_suffixes = [".c", ".cpp", ".cs", ".css", ".go", ".h", ".java", ".js", ".jsx", ".kt", ".php", ".py", ".rb", ".rs", ".sh", ".sql", ".swift", ".ts", ".tsx", ".vue"]
skip_dirs = [".git", ".claude", ".venv", "__pycache__", "node_modules", "target", "dist", "build", ".pytest_cache"]
ignore_files = ["doc_kit.py", "scripts/doc_kit.py", "tests/test_doc_kit.py"]
external_docs = []
[kinds.rule]
dir = "rules"
state_field = "State"
state = '(to define|provisional · .+|settled · .+)'
template = ["State", [["Rule"], ["Question", "Options", "Recommendation"]], "Diagram", "?Details", "?Example", "Why", "Impacts", "Resolved by"]
index_link = "Resolved by"
index_columns = ["title", "state", "links"]
index_headers = ["Rule", "State", "Resolved by"]
[kinds.sheet]
dir = "platform"
state_field = "State"
state = '(to define|provisional · .+|settled · .+)'
template = ["State", "Resolves", [["Solution"], ["Question", "Options", "Recommendation"]], "Diagram", "?How", "?Limits", "?Why", "Tickets"]
index_link = "Resolves"
index_columns = ["title", "links", "state"]
index_headers = ["Sheet", "Resolves", "State"]
[kinds.ticket]
dir = "tickets"
state_field = "State"
state = '(to specify|to do|in progress|blocked · [^·]+)( · .+)?'
template = ["State", "Implements", "Goal", "?Diagram", "Scope", "Done when", "Start"]
index_link = "Implements"
index_columns = ["title", "state", "links"]
index_headers = ["Ticket", "State", "Implements"]
[starter_text]
'''

FIELD = re.compile(r"^\*\*([^*]+)\*\* :\s?(.*)$")
LINK = re.compile(r"\[([^\[\]]*)\]\(<([^>]+)>\)|\[([^\[\]]*)\]\(([^()]+)\)")
FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})(.*)$")
BULLET = re.compile(r"^(\s*)[-+*]\s+\S")
REMOTE = re.compile(r"^(?:[a-z][a-z0-9+.-]*:|//)", re.I)
KINDS = ("rule", "sheet", "ticket")


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8")


def display(path: Path, root: Path) -> str:
    return path.relative_to(root).as_posix() if path.is_relative_to(root) else path.as_posix()


def configuration(root: Path | None, config_path: Path | None) -> tuple[Path, dict]:
    cwd = Path.cwd()
    if root is None:
        root = next((p for p in (cwd, *cwd.parents) if (p / "doc-kit.toml").is_file()), cwd)
    root = root.resolve()
    config_path = config_path or root / "doc-kit.toml"
    config = tomllib.loads(DEFAULTS)
    if config_path.is_file():
        overrides = tomllib.loads(read(config_path))
        for kind, values in overrides.pop("kinds", {}).items():
            config["kinds"][kind].update(values)
        config.update(overrides)
    return root, config


def markdown_links(text: str):
    for match in LINK.finditer(text):
        angle_label, angle_target, label, target = match.groups()
        yield (angle_label, angle_target) if angle_target is not None else (label, target.strip())


def fence_change(line: str, opening: str | None) -> str | None:
    match = FENCE.match(line)
    if not match:
        return opening
    marker, tail = match.groups()
    if opening is None:
        return marker
    if marker[0] == opening[0] and len(marker) >= len(opening) and not tail.strip():
        return None
    return opening


@dataclass
class Page:
    path: Path
    kind: str
    title: str
    fields: dict[str, str]
    order: list[str]
    state: str

    def links(self, field: str):
        yield from local_links(self.path, self.fields.get(field, ""))


def local_links(source: Path, text: str):
    for label, destination in markdown_links(text):
        if not REMOTE.match(destination):
            path = unquote(destination.partition("#")[0].partition("?")[0])
            target = (source.parent / path).resolve() if path else source.resolve()
            yield label.strip("`"), target


def page_title(first_line: str) -> str:
    return first_line[2:].strip() if first_line.startswith("# ") else ""


def parse_page(path: Path, kind: str, body: str, config: dict, error) -> Page:
    lines = body.splitlines()
    title = page_title(lines[0]) if lines else ""
    if not title:
        error("the first line must be the title (# Title)")
    if len(lines) > config["max_page_lines"]:
        error(f"{len(lines)} lines, maximum {config['max_page_lines']}")

    fields, order = {}, []
    current, opening, start, bullets, indent = "", None, 0, 0, None
    for number, line in enumerate(lines, 1):
        if "\u00a7" in line:
            error(f"line {number}: cite sections by name")
        fence = fence_change(line, opening)
        if fence != opening:
            if opening is None:
                start, bullets = number, 0
            elif number - start - 1 > config["max_fence_lines"]:
                error(f"fence at line {start}: more than {config['max_fence_lines']} lines")
            opening = fence
            continue
        if opening is not None:
            continue
        if bullet := BULLET.match(line):
            level = len(bullet[1].expandtabs(4))
            bullets = bullets + 1 if level == indent else 1
            indent = level
            if bullets == config["max_bullets"] + 1:
                error(f"line {number}: more than {config['max_bullets']} bullets")
        elif line.strip():
            bullets = 0

        match = FIELD.match(line)
        if match:
            current, value = match.groups()
            order.append(current)
            fields[current] = value
            if number > 1 and lines[number - 2].strip():
                error(f"line {number}: a blank line must precede {current!r}")
        elif current and line.strip():
            fields[current] += "\n" + line
    if opening is not None:
        error(f"fence at line {start} is unclosed")
    state = fields.get(config["kinds"][kind]["state_field"], "").strip()
    return Page(path, kind, title, fields, order, state)


def check_order(order: list[str], template: list) -> str | None:
    position = 0
    for step in template:
        found = order[position] if position < len(order) else "end of page"
        if isinstance(step, list):
            branch = next((branch for branch in step if branch[0] == found), None)
            if branch is None:
                choices = " or ".join(" · ".join(branch) for branch in step)
                return f"expected {choices}, found {found!r}"
            actual = order[position:position + len(branch)]
            if actual != branch:
                return f"expected {' · '.join(branch)}, found {' · '.join(actual)}"
            position += len(branch)
        elif step.startswith("?"):
            position += found == step[1:]
        elif found != step:
            return f"expected {step!r}, found {found!r}"
        else:
            position += 1
    if position < len(order):
        return f"unexpected field {order[position]!r}"
    return None


def doc_files(docs: Path, config: dict):
    for path in sorted(docs.rglob("*.md")):
        if path.is_file() and path.relative_to(docs).parts[0] != config["archive_dir"]:
            yield path


def page_kind(path: Path, docs: Path, config: dict) -> str:
    parts = path.relative_to(docs).parts
    if len(parts) >= 3 and path.name != "index.md":
        return next((kind for kind in KINDS if config["kinds"][kind]["dir"] == parts[0]), "")
    return ""


def table_row(cells) -> str:
    return "| " + " | ".join(str(cell) for cell in cells) + " |"


def table_header(headers: list[str]) -> str:
    return table_row(headers) + "\n|" + "---|" * len(headers)


def index_tables(docs: Path, config: dict, pages: list[Page]):
    by_directory: dict[Path, list[Page]] = {}
    for page in pages:
        by_directory.setdefault(page.path.parent, []).append(page)

    for kind in KINDS:
        spec = config["kinds"][kind]
        base = docs / spec["dir"]
        if not base.is_dir():
            continue
        groups = sorted(path for path in base.iterdir() if path.is_dir())
        nested = [path for path in by_directory if path.is_relative_to(base) and path not in groups]
        for group in sorted([*groups, *nested]):
            rows = [table_header(spec["index_headers"])]
            for page in sorted(by_directory.get(group, []), key=lambda page: page.title):
                labels = ", ".join(label for label, _ in page.links(spec["index_link"]))
                cells = {
                    "title": f"[{page.title}]({page.path.name})",
                    "state": page.state,
                    "links": labels or config["empty_links"],
                }
                rows.append(table_row(cells[column] for column in spec["index_columns"]))
            yield group / "index.md", "\n".join(rows)

        if kind == "ticket":
            rows = [table_header(config["ticket_group_headers"])]
            for group in groups:
                index = group / "index.md"
                first = read(index).partition("\n")[0] if index.is_file() else ""
                title = page_title(first) or group.name
                rows.append(table_row((f"[{title}]({group.name}/index.md)", len(by_directory.get(group, [])))))
            yield base / "index.md", "\n".join(rows)


def check_indexes(docs: Path, config: dict, pages: list[Page], write: bool, errors: list):
    start, end = config["index_start"], config["index_end"]
    pattern = re.compile(rf"^{re.escape(start)}\n(.*?)^{re.escape(end)}$", re.M | re.S)
    for path, table in index_tables(docs, config, pages):
        if not path.is_file():
            errors.append((path, "index is missing"))
            continue
        body = read(path)
        match = pattern.search(body)
        if not match or body.splitlines().count(start) != 1 or body.splitlines().count(end) != 1:
            errors.append((path, f"expected one ordered pair of markers {start} / {end}"))
        elif match[1].strip() != table:
            if write:
                path.write_text(body[:match.start(1)] + table + "\n" + body[match.end(1):], encoding="utf-8")
                print(f"{path.relative_to(docs.parent)}: updated index")
            else:
                errors.append((path, "stale index table, run index --write"))


def check_docs(root: Path, config: dict, write: bool) -> int:
    docs = root / config["docs_dir"]
    errors = []
    pages = {}
    for path in doc_files(docs, config):
        kind = page_kind(path, docs, config)
        if not kind:
            continue
        page = parse_page(path, kind, read(path), config, lambda message: errors.append((path, message)))
        spec = config["kinds"][kind]
        if message := check_order(page.order, spec["template"]):
            errors.append((path, message))
        if not re.fullmatch(spec["state"], page.state):
            errors.append((path, f"invalid state {page.state!r}"))
        if kind == "ticket":
            match = re.fullmatch(config["ticket_title"], page.title)
            if not match:
                errors.append((path, "ticket title must be ID · Goal"))
            elif not path.name.startswith(match[1] + "-"):
                errors.append((path, f"filename must start with {match[1]}-"))
        pages[path.resolve()] = page

    for page in pages.values():
        for field in page.fields:
            for _, target in page.links(field):
                if not target.is_file():
                    errors.append((page.path, f"{field!r} links to missing file {display(target, root)}"))
        for kind, field, peer_kind, peer_field in config["reciprocal"]:
            if page.kind != kind:
                continue
            for _, target in page.links(field):
                peer = pages.get(target)
                if peer and peer.kind == peer_kind:
                    if page.path.resolve() not in {back for _, back in peer.links(peer_field)}:
                        errors.append((page.path, f"{field!r} links to {peer.path.name}, whose {peer_field!r} does not link back"))

    check_indexes(docs, config, list(pages.values()), write, errors)
    for path, message in errors:
        print(f"{display(path, root)}: {message}")
    print(f"{len(pages)} pages follow their template" if not errors else f"{len(errors)} errors across {len(pages)} pages")
    return int(bool(errors))


BARE_PATH = r"(?:[\w.~-]+/)*[\w-][\w.~-]*\.md"
NUMBERED = re.compile(r"(?::(\d+))?[`'\")\]]*[ \t]*(\u00a7[ \t]*\d+[\w.]*)?")
CITATION = re.compile(
    rf"{LINK.pattern}|[a-z][a-z0-9+.-]*://[^\s<>]+"
    rf"|(?:\\[a-z]|(?<![\w./\\-]))(?P<bare>{BARE_PATH})(?![\w/-]|\.\w)(?P<anchor>#[\w%.-]+)?",
    re.I,
)
MARKDOWN_TARGET = re.compile(r"(?P<path>.+?\.md)(?::(?P<line>\d+))?(?:#(?P<anchor>.*))?$", re.I)


def citations_in(line: str):
    for match in CITATION.finditer(line):
        _, angle_target, _, target = match.groups()[:4]
        bare = match["bare"]
        if not (angle_target or target or bare):
            continue
        suffix = NUMBERED.match(line, match.end())
        anchor, cited_line, section = match["anchor"], suffix[1], suffix[2]
        if bare:
            path = bare
            anchor = anchor[1:] if anchor else None
        else:
            destination = (angle_target or target).strip()
            parsed = MARKDOWN_TARGET.fullmatch(destination)
            if not parsed or REMOTE.match(destination):
                continue
            path, inline_line, anchor = parsed.groups()
            cited_line = inline_line or cited_line
        yield unquote(path), anchor, cited_line, section, bare is None


def git_files(root: Path) -> list[Path] | None:
    try:
        result = subprocess.run(
            ["git", "-C", str(root), "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
            capture_output=True,
            check=False,
        )
    except FileNotFoundError:
        return None
    if result.returncode:
        return None
    return sorted({root / os.fsdecode(name) for name in result.stdout.split(b"\0") if name})


def walk_files(root: Path, base: Path, config: dict, suffixes: set[str], listed: list[Path] | None):
    skip = set(config["skip_dirs"])
    if skip.intersection(base.relative_to(root).parts):
        return
    if listed is not None:
        for path in listed:
            if (path.suffix in suffixes and path.is_relative_to(base)
                    and not skip.intersection(path.relative_to(root).parts[:-1]) and path.is_file()):
                yield path
        return
    if base.is_file():
        if base.suffix in suffixes:
            yield base
        return
    for directory, dirs, names in os.walk(base):
        dirs[:] = sorted(name for name in dirs if name not in skip)
        for name in sorted(names):
            if Path(name).suffix in suffixes:
                path = Path(directory) / name
                if path.is_file():
                    yield path


def heading_anchors(path: Path) -> set[str]:
    anchors = set()
    opening, previous = None, ""
    for line in read(path).splitlines():
        fence = fence_change(line, opening)
        heading = ""
        if fence != opening or fence:
            previous = ""
        elif atx := re.match(r"^ {0,3}#{1,6}(?:[ \t]+(.*)|$)", line):
            heading = re.sub(r"[ \t]+#+[ \t]*$", "", atx[1] or "")
            previous = ""
        elif re.fullmatch(r" {0,3}(?:=+|-+)[ \t]*", line):
            heading, previous = previous, ""
        else:
            previous = line.strip() if not re.match(r"^(?: {4}|\t| {0,3}(?:>|[-*+]\s))", line) else ""
        opening = fence
        if not heading:
            continue
        heading = LINK.sub(lambda match: match[1] if match[2] else match[3], heading)
        heading = re.sub(r"(?<!\w)(_+)(?=\S)(.+?)(?<=\S)\1(?!\w)", r"\2", heading)
        heading = unescape(re.sub(r"<[^>]+>", "", heading)).strip().lower()
        slug = "".join(
            "-" if char.isspace() else char
            for char in heading
            if char.isspace() or char in "-_" or unicodedata.category(char)[0] in "LMN"
        )
        anchor = slug
        number = 1
        while anchor in anchors:
            anchor = f"{slug}-{number}"
            number += 1
        anchors.add(anchor)
    return anchors


def classify(source: Path, citation: tuple, docs: dict, external: set, anchors: dict, root: Path):
    path, anchor, cited_line, section, markdown = citation
    if section:
        return "section number", "cite sections by name"
    name = Path(path).name
    if path in external or name in external:
        if not cited_line:
            return "ok", "configured external document"
        return "line citation", "cite a heading instead of a line"
    if markdown or path.startswith(("./", "../")):
        target = (source.parent / path).resolve()
        candidates = [target] if target.is_file() else []
    else:
        suffix = Path(path).parts
        candidates = [p for p in docs.get(name, []) if p.parts[-len(suffix):] == suffix]
    if not candidates:
        return "missing file", "document not found"
    if len(candidates) > 1:
        return "ambiguous", ", ".join(display(p, root) for p in candidates)
    target = candidates[0]
    if cited_line:
        return "line citation", "cite a heading instead of a line"
    if anchor:
        if target not in anchors:
            anchors[target] = heading_anchors(target)
        if unquote(anchor) not in anchors[target]:
            return "missing anchor", display(target, root)
    return "ok", display(target, root)


def json_text(value) -> str:
    return json.dumps(value, ensure_ascii=False, indent=2) + "\n"


def scan_citations(root: Path, config: dict, args: argparse.Namespace) -> int:
    listed = git_files(root)
    docs: dict[str, list[Path]] = {}
    for path in walk_files(root, root, config, {".md"}, listed):
        docs.setdefault(path.name, []).append(path)
    sources = set()
    suffixes = set(config["code_suffixes"])
    for base in config["code_roots"]:
        sources.update(walk_files(root, root / base, config, suffixes, listed))

    ignored, external = set(config["ignore_files"]), set(config["external_docs"])
    reports = {path.resolve() for path in (args.baseline, args.against) if path}
    reports.add(Path(__file__).resolve())
    anchors, counts = {}, Counter()
    errors = []
    known = Counter(tuple(item) for item in json.loads(read(args.against))) if args.against else Counter()
    new_errors = 0
    for source in sorted(sources):
        name = source.relative_to(root).as_posix()
        if name in ignored or source.resolve() in reports:
            continue
        for line_number, line in enumerate(source.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
            for citation in citations_in(line):
                path, anchor, cited_line, section, _ = citation
                cite = path + (f":{cited_line}" if cited_line else "") + (f"#{anchor}" if anchor is not None else "")
                cite += f" {section}" if section else ""
                kind, detail = classify(source, citation, docs, external, anchors, root)
                counts[kind] += 1
                if kind == "ok":
                    continue
                new = False
                if kind != "line citation":
                    key = (name, cite, kind)
                    errors.append(key)
                    if known[key]:
                        known[key] -= 1
                    else:
                        new_errors += 1
                        new = bool(args.against)
                status = " (warning)" if kind == "line citation" else " (new)" if new else ""
                print(f"{name}:{line_number}: {kind}{status}: {cite} ({detail})")
    if args.baseline:
        args.baseline.write_text(json_text(sorted(errors)), encoding="utf-8")
        print(f"{args.baseline}: wrote baseline with {len(errors)} errors")
    totals = " · ".join(f"{count} {kind}" for kind, count in sorted(counts.items()))
    print(f"{sum(counts.values())} citations" + (f" · {totals}" if totals else ""))
    return int(bool((args.check or args.against) and new_errors))


def summary(root: Path, config: dict, out: Path | None) -> int:
    docs = root / config["docs_dir"]
    out = out.resolve() if out else None
    nested_out = out if out and docs in out.parents else None
    entries, directories = [], set()
    for path in doc_files(docs, config):
        if nested_out and path.is_relative_to(nested_out):
            continue
        relative = path.relative_to(docs)
        body = read(path)
        first, _, rest = body.partition("\n")
        kind = page_kind(path, docs, config)
        state = ""
        if kind:
            page = parse_page(path, kind, body, config, lambda _: None)
            state = page.state
            links = {target for field in page.fields for _, target in page.links(field)}
        else:
            links = {target for _, target in local_links(path, rest)}
        linked = sorted(os.path.relpath(target, docs) for target in links if target.suffix == ".md")
        plain = LINK.sub(lambda match: match[1] if match[2] else match[3], rest)
        plain = " ".join(re.sub(r"[*`#>|]+", " ", plain).split())
        entries.append(dict(path=relative.as_posix(), title=page_title(first) or path.stem,
                            kind=kind or "free", state=state, linked_pages=linked, text=plain))
        if path.parent != docs:
            directories.add(path.parent)
        if out and out != docs:
            target = out / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(path.read_bytes())
    folders = []
    for directory in sorted(directories):
        index = directory / "index.md"
        title = page_title(read(index).partition("\n")[0]) if index.is_file() else ""
        folders.append(dict(path=directory.relative_to(docs).as_posix(), title=title or directory.name))
    result = json_text(dict(directories=folders, pages=entries))
    if out:
        out.mkdir(parents=True, exist_ok=True)
        (out / "summary.json").write_text(result, encoding="utf-8")
        print(f"{len(entries)} pages exported to {out}")
    else:
        print(result, end="")
    return 0


def template_fields(template: list):
    for step in template:
        if isinstance(step, str):
            yield step.removeprefix("?")
        else:
            for branch in step:
                yield from template_fields(branch)


def starter_replacements(defaults: dict, config: dict) -> dict[str, str]:
    replacements = dict(config["starter_text"])
    for key in ("index_start", "index_end"):
        replacements[defaults[key]] = config[key]
    replacements[table_header(defaults["ticket_group_headers"])] = table_header(config["ticket_group_headers"])
    for kind in KINDS:
        old, new = defaults["kinds"][kind], config["kinds"][kind]
        replacements[f"{old['dir']}/"] = f"{new['dir']}/"
        replacements[table_header(old["index_headers"])] = table_header(new["index_headers"])
        for left, right in zip(template_fields(old["template"]), template_fields(new["template"])):
            replacements[f"**{left}**"] = f"**{right}**"
    return replacements


def create_file(path: Path, content: bytes):
    path.parent.mkdir(parents=True, exist_ok=True)
    try:
        with path.open("xb") as file:
            file.write(content)
    except FileExistsError:
        print(f"Skipped {path}")
    else:
        print(f"Created {path}")


def install(target: Path, preset: str) -> int:
    kit = Path(__file__).resolve().parent
    skeleton = kit / "skeleton"
    preset_path = kit / "presets" / f"{preset}.toml"
    if not skeleton.is_dir() or not preset_path.is_file():
        raise ValueError("init needs the skeleton/ and presets/ directories from doc-kit")
    config = tomllib.loads(read(preset_path))
    defaults = tomllib.loads(DEFAULTS)
    replacements = starter_replacements(defaults, config)
    pattern = re.compile("|".join(map(re.escape, sorted(replacements, key=len, reverse=True))))
    dirs = {defaults["kinds"][kind]["dir"]: config["kinds"][kind]["dir"] for kind in KINDS}
    for path in sorted(skeleton.rglob("*")):
        if not path.is_file():
            continue
        relative = path.relative_to(skeleton)
        parts = relative.parts
        if parts[0] == "docs" and len(parts) >= 3:
            relative = Path(parts[0], dirs.get(parts[1], parts[1]), *parts[2:])
        content = pattern.sub(lambda match: replacements[match[0]], read(path)) if preset != "en" else read(path)
        create_file(target / relative, content.encode("utf-8"))
    create_file(target / "doc-kit.toml", preset_path.read_bytes())
    create_file(target / "scripts" / "doc_kit.py", Path(__file__).read_bytes())
    return 0


def install_agent(target: Path) -> int:
    agent = Path(__file__).resolve().parent / "agent"
    if not agent.is_dir():
        raise ValueError("agent needs the agent/ directory from doc-kit")
    for path in sorted(agent.rglob("*")):
        if path.is_file() and "__pycache__" not in path.parts:
            destination = target / path.relative_to(agent)
            create_file(destination, path.read_bytes())
            if os.access(path, os.X_OK):
                destination.chmod(destination.stat().st_mode | 0o111)
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, help="project root")
    parser.add_argument("--config", type=Path, help="override the config file")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("check", help="check templates, links, backlinks and index tables")
    index = commands.add_parser("index", help="regenerate marked index tables")
    index.add_argument("--write", action="store_true", required=True)
    citations = commands.add_parser("citations", help="check doc references in source files")
    citations.add_argument("--check", action="store_true")
    citations.add_argument("--baseline", type=Path, metavar="FILE")
    citations.add_argument("--against", type=Path, metavar="FILE")
    overview = commands.add_parser("summary", help="export the documentation catalog as JSON")
    overview.add_argument("--out", type=Path, metavar="DIR")
    init = commands.add_parser("init", help="install the starter documentation in a project")
    init.add_argument("target", type=Path, metavar="TARGET_DIR")
    init.add_argument("--preset", choices=("en", "fr"), default="en")
    agent = commands.add_parser("agent", help="install the agent rules, writing rules and skills")
    agent.add_argument("--target", type=Path, default=Path.home() / ".claude", metavar="DIR")
    args = parser.parse_args()
    try:
        if args.command == "init":
            return install(args.target, args.preset)
        if args.command == "agent":
            return install_agent(args.target)
        if args.config is not None and not args.config.is_file():
            raise ValueError(f"{args.config}: config file is missing")
        root, config = configuration(args.root, args.config)
        if args.command in ("check", "index"):
            return check_docs(root, config, args.command == "index")
        if args.command == "citations":
            return scan_citations(root, config, args)
        return summary(root, config, args.out)
    except (OSError, ValueError, UnicodeError) as error:
        print(error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
