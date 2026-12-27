"""Check the reports of a test run against the lists they are about.

    python3 scripts/check-reports.py <folder with suite.json, tasvideos.json, ...>

The runner's exit code already says whether everything passed. This is a second
opinion that shares no code with the runner: it counts the lists itself, so a
report that is missing, old, cut short or about another list is noticed, and so
is a runner that leaves something out and still calls the list passed.
"""

import hashlib
import json
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
TESTS = REPO / "tests"


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def recorded_inputs():
    """The hashes in tests/inputs.sha256, by path below the repository."""
    hashes = {}
    for line in (TESTS / "inputs.sha256").read_text(encoding="utf-8").splitlines():
        if line.strip() and not line.startswith("#"):
            digest, name = line.split(maxsplit=1)
            hashes[(TESTS / name.lstrip("*")).resolve()] = digest.lower()
    return hashes


def list_entries(path):
    """Line number, ROM and whether it is scored, for every test of a list."""
    entries = {}
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if line.strip() and not line.lstrip().startswith("#"):
            words = line.split()
            entries[number] = (words[0], "info" not in words[2:])
    return entries


def check_list(report, path, inputs):
    entries = list_entries(path)
    yield report["list_sha256"] == sha256(path), "the report is about another version of the list"
    yield report["filter"] is None, "only a part of the list was run"
    results = {r["line"]: r for r in report["results"]}
    yield len(results) == len(report["results"]), "a line was reported twice"
    yield results.keys() == entries.keys(), f"{len(entries)} tests in the list, {len(results)} in the report"
    for number, (rom, scored) in entries.items():
        result = results.get(number)
        if result is None:
            continue
        where = f"line {number}, {rom}"
        yield result["rom"] == rom, f"{where}: the report names {result['rom']}"
        yield (result["category"] == "scored") == scored, f"{where}: scored in one, not in the other"
        yield not scored or (result["passed"] is True and result["status"] == "PASS"), f"{where}: {result['status']}"
        file = (TESTS / rom).resolve()
        yield file.is_file() and result["sha256"] == sha256(file), f"{where}: another file was run"
        if REPO / "test-roms" in file.parents:
            yield result["sha256"] == inputs.get(file), f"{where}: not the file recorded in inputs.sha256"
    wanted = sum(scored for _, scored in entries.values())
    yield wanted > 0 and report["passed"] == report["scored"] == wanted, (
        f"{report['passed']}/{report['scored']} reported, {wanted} scored tests in the list"
    )


def check_accuracycoin(report, inputs):
    table = TESTS / "accuracycoin_tests.tsv"
    rows = [r.split("\t") for r in table.read_text(encoding="utf-8").splitlines() if r.strip() and r[0] != "#"]
    # What the ROM leaves below $0400 is an observation, not a test.
    scored = [(suite, test, int(address, 16)) for suite, test, address in rows if int(address, 16) >= 0x400]
    rom = (REPO / "test-roms/accuracycoin/AccuracyCoin.nes").resolve()
    yield report["table_sha256"] == sha256(table), "the report is about another version of the table"
    yield report["rom_sha256"] == inputs.get(rom), "not the ROM recorded in inputs.sha256"
    yield report["partial"] is False and report["finished"] is True, "the run is not complete"
    reported = [(t["suite"], t["test"], int(t["address"], 16)) for t in report["tests"]]
    yield reported == scored and scored, "the tests in the report are not those of the table, each once and in order"
    for t in report["tests"]:
        # The ROM's own code for a pass, with a variant of the behaviour in the upper bits.
        good = t["value"] & 3 == 1 and t["passed"] is True and t["status"] == "PASS"
        yield good, f"{t['suite']}, {t['test']}: {t['status']}, value {t['value']}"
    counts = {k: report.get(k) for k in ("passed", "total", "rom_tally_passed", "rom_tally_total")}
    yield set(counts.values()) == {len(scored)}, f"{len(scored)} scored tests in the table, but the totals are {counts}"


def check_page(page, name, report):
    """The .md report is what people read: it has to say the same."""
    lines = page.splitlines()
    if name == "accuracycoin":
        verdict, total = "- PASSED", f"**AccuracyCoin: {report['passed']}/{report['total']} passed**"
    else:
        verdict, total = f"**PASSED** (nes-headless {report['version']})", f"- {report['passed']}/{report['scored']} scored tests passed"
    for line in (verdict, total):
        yield lines.count(line) == 1, f"the .md report does not say \"{line}\""
    rows = report["tests"] if name == "accuracycoin" else report["results"]
    found = sum(line.startswith("| ") for line in lines) - sum(line.startswith("|---") for line in lines)
    yield found == len(rows), f"the .md report has {found} results instead of {len(rows)}"


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    folder = Path(sys.argv[1])
    inputs = recorded_inputs()
    mistakes = []
    for name in ("suite", "tasvideos", "games", "accuracycoin"):
        found = []
        try:
            report = json.loads((folder / f"{name}.json").read_text(encoding="utf-8"))
            found.append((report["verdict"] == "PASSED" and report["problems"] == [], f"verdict: {report['verdict']}"))
            if name == "accuracycoin":
                found += check_accuracycoin(report, inputs)
            else:
                found += check_list(report, TESTS / f"{name}.txt", inputs)
            found += check_page((folder / f"{name}.md").read_text(encoding="utf-8"), name, report)
        except (OSError, ValueError, KeyError, TypeError) as e:
            found.append((False, f"no usable report: {type(e).__name__}: {e}"))
        wrong = [text for ok, text in found if not ok]
        print(f"{name}: {len(found)} checks, {len(wrong)} wrong")
        mistakes += [f"{name}: {text}" for text in wrong]
    if mistakes:
        sys.exit("\n".join(mistakes))


if __name__ == "__main__":
    main()
