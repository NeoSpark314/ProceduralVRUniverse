#!/usr/bin/env python3
"""Checks a change and says in a few lines what it did. Full output goes to out/check/*.log.

  check.py                 everything that the changes since main can affect
  check.py ASPECT ...      one part only, quicker while you work on it (names: check.py map)
  check.py all             every test, view, the browser build and the budget
  check.py budget          flies all routes and counts triangles and draw calls (about a minute)
  check.py popping         looks for sudden changes while flying, and says what causes them (minutes without a graphics
                           card; one flight only: check.py popping --route lowland). See docs/CONTINUITY.md
  check.py web             compiles the browser version, and runs it if the tools are there
  check.py map             which files, tests and views belong to which aspect

  --views a,b              look at these views only; without an aspect, run no tests
  --variant haze=pixel     compare this variant with the default instead of old with new code; likewise
  --vs last | COMMIT       compare pictures with the previous run, or with another commit
  --rows 3                 how many changed views the comparison picture shows

Changed pictures are reported, not failed: whether a change is right is for you to judge.
Pictures of older commits are kept in out/base. Delete that folder after changing the graphics driver.
Exit code: 0 passed, 1 failed, 2 something could not be checked."""
import argparse, concurrent.futures, fnmatch, json, os, pathlib, re, shutil, subprocess, sys, time

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "out" / "check"
EXE = ".exe" if os.name == "nt" else ""
LAB = ROOT / "target" / "debug" / f"pvu-lab{EXE}"
CLEAR = 15  # strength of a pop that ColorVideoVDP sees as well, docs/CONTINUITY.md
TRIANGLES, DRAWS = 1_200_000, 200  # docs/EXPERIMENTS.md, both eyes together
VIEWS = "hover dusk pillars cave river meadow above orbit forest edge planet rings between moon".split()

# Aspect: files, packages to test, views that show it. A file listed nowhere counts as shared and checks everything.
SHADERS = "crates/render/shaders/"
ASPECTS = {
    "terrain": (["crates/world/src/terrain.rs", "crates/world/src/noise.rs", "crates/world/src/cube.rs",
                 *(SHADERS + f + ".wgsl" for f in "terrain terrain_fn patch gen_patch noise cube surface bake".split())],
                ["pvu-world", "pvu-lab"], "forest river meadow rings moon edge planet"),
    "rocks": (["crates/world/src/landmark.rs", "crates/render/src/landmarks.rs", SHADERS + "landmark.wgsl"],
              ["pvu-world", "pvu-app"], "hover dusk pillars cave orbit"),
    "clouds": (["crates/render/src/banks.rs", SHADERS + "sea.wgsl"], ["pvu-lab"], "hover dusk above orbit edge"),
    "sky": ([SHADERS + "atmosphere.wgsl", SHADERS + "space.wgsl"], ["pvu-lab"], "dusk edge planet rings between"),
    "trees": ([SHADERS + "tree.wgsl", SHADERS + "trees.wgsl", SHADERS + "trees_grow.wgsl"], ["pvu-lab"], "forest river meadow rings moon"),
    "streaming": (["crates/stream/*"], ["pvu-stream"], "forest edge planet moon"),
    "flight": (["crates/app/src/pilot.rs", "crates/app/src/routes.rs"], ["pvu-app"], "hover pillars river forest"),
    "web": (["crates/web/*", "web/*", "scripts/build-web.sh", "scripts/serve.py", "scripts/stamp-web.sh",
             "tests/web-smoke.mjs"], [], ""),
    "shared": (["crates/world/src/system.rs", "crates/world/src/style.rs", "crates/render/src/*", SHADERS + "common.wgsl",
                "crates/app/src/*", "crates/lab/*", "Cargo.*"], ["all"], "all"),
}
NO_CHECK = ["*.md", "LICENSE", ".gitignore", ".github/*", "scripts/check.py"]

status = 0
started = time.time()


def say(name, text):
    """One aspect of the result: a name, then lines that belong to it."""
    first, *rest = str(text).strip().split("\n")
    print(f"{name:<7} {first}", *(f"        {l}" for l in rest), sep="\n", flush=True)


def worse(level):
    global status
    status = 1 if 1 in (status, level) else max(status, level)


def run(log, cmd, cwd=ROOT, **env):
    """Runs a command, keeps its whole output in a log, and returns (ok, output)."""
    try:
        p = subprocess.run([str(c) for c in cmd], cwd=cwd, env={**os.environ, **env}, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        ok, text = p.returncode == 0, p.stdout.decode("utf-8", "replace")
    except FileNotFoundError:
        ok, text = False, f"{cmd[0]} is not installed"
    (OUT / f"{log}.log").write_text(text, encoding="utf-8")
    return ok, text


def git(*a, cwd=ROOT):
    p = subprocess.run(["git", *a], cwd=cwd, capture_output=True, text=True)
    return p.stdout.strip() if p.returncode == 0 else None


def short(text, n=12):
    lines = [l[:240] for l in text.strip().split("\n")]
    return "\n".join(lines[:n] + ([f"... {len(lines) - n} more lines"] if len(lines) > n else []))


def compiler_errors(text):
    """`file:line:col: error: ...`, one line each. Warnings only when there is no error."""
    hits = [l for l in text.split("\n") if re.search(r": error(\[|:)", l)] or re.findall(r"^error.*", text, re.M)
    return short("\n".join(dict.fromkeys(hits)) or text[-800:], 6)


def panic(text):
    """The useful part of a crash. A faulty shader line is traced back to its file."""
    if "no graphics adapter" in text:
        return "no graphics adapter. On Linux without a graphics card: apt-get install mesa-vulkan-drivers"
    m = re.search(r"panicked at (.*?):\n(.*?)(?:\nnote: |\n\n\n|\Z)", text, re.S)
    if not m:
        return short(text[-600:])
    what = m[2].strip()
    if line := re.search(r"^line: (.+)$", what, re.M):
        for f in sorted((ROOT / SHADERS).glob("*.wgsl")):
            for i, l in enumerate(f.read_text(encoding="utf-8").split("\n"), 1):
                if l.rstrip() == line[1].rstrip():
                    return short(f"{f.relative_to(ROOT).as_posix()}:{i}: {what[:line.start()].strip()}")
    return short(f"{m[1]}: {what}" if not what.startswith("shader") else what)


def build(log, cwd=ROOT, target=ROOT / "target"):
    return run(log, ["cargo", "build", "-p", "pvu-lab", "--message-format", "short"], cwd, CARGO_TARGET_DIR=str(target))


def tests(packages):
    pick = ["--workspace"] if "all" in packages else [x for p in packages for x in ("-p", p)]
    ok, text = run("tests", ["cargo", "test", "--no-fail-fast", "--message-format", "short", *pick])
    passed = sum(map(int, re.findall(r"(\d+) passed", text)))
    if ok:
        return 0, f"{passed} passed"
    failed = dict.fromkeys(re.findall(r"^test (\S+) \.\.\. FAILED", text, re.M))
    if not failed:
        return 1, "did not run\n" + compiler_errors(text)
    lines = [f"{len(failed)} failed, {passed} passed"]
    for name in list(failed)[:5]:
        part = re.search(rf"^---- {re.escape(name)} stdout ----\n(.*?)(?=^---- |^failures:)", text, re.S | re.M)
        lines.append(f"{name}: {panic(part[1]) if part else 'see log'}")
    return 1, "\n".join(lines)


def draw(lab, out, views, variants=""):
    """Draws views with one process per four, which is quickest on a software renderer. Returns an error or None."""
    out.mkdir(parents=True, exist_ok=True)
    n = min(4, os.cpu_count() or 1, len(views))
    parts = [views[i::n] for i in range(n)]
    with concurrent.futures.ThreadPoolExecutor(n) as pool:
        job = lambda i: run(f"draw-{out.name}-{i}", [lab, "views", f"out={out}", "pick=" + ",".join(parts[i]), f"variants={variants}"], LP_NUM_THREADS="1")
        results = list(pool.map(job, range(n)))
    bad = next((t for ok, t in results if not ok), None)
    if bad is None and not all((out / f"{v}.png").exists() for v in views):
        return "that version has no `views` command yet"
    return panic(bad) if bad else None


def base_views(commit, views):
    """Pictures of another commit, drawn once and kept. Returns (directory, error)."""
    home = OUT.parent / "base"
    out, lab = home / commit[:12], home / f"lab-{commit[:12]}{EXE}"
    missing = [v for v in views if not (out / f"{v}.png").exists()]
    if not missing:
        return out, None
    if not lab.exists():
        src = home / "src"
        git("worktree", "prune")
        made = git("checkout", "--force", "--detach", commit, cwd=src) if (src / ".git").exists() else git("worktree", "add", "--detach", str(src), commit)
        if made is None:
            return out, f"cannot check out {commit[:7]}"
        # Never share the target folder: Cargo would take one version's files for the other's.
        ok, text = build("build-base", src, home / "target")
        if not ok:
            return out, f"{commit[:7]} does not build\n" + compiler_errors(text)
        shutil.copy2(home / "target" / "debug" / LAB.name, lab)
    return out, draw(lab, out, missing)


def look(views, old, new, against, rows):
    ok, text = run("compare", [LAB, "compare", f"old={old}", f"new={new}", "pick=" + ",".join(views), f"sheet={OUT / 'look.png'}", f"rows={rows}"])
    text = text.replace(str(ROOT) + os.sep, "")
    return (0, f"against {against}: {short(text, 30)}") if ok else (1, panic(text))


def budget():
    routes = re.findall(r'^    \("(\w+)", Route::', (ROOT / "crates/app/src/routes.rs").read_text(encoding="utf-8"), re.M)
    job = lambda r: run(f"budget-{r}", [LAB, "replay", f"route={r}", "frames=50", "size=64x64", f"out={OUT / f'budget-{r}.json'}"], LP_NUM_THREADS="1")
    with concurrent.futures.ThreadPoolExecutor(min(4, os.cpu_count() or 1)) as pool:
        results = dict(zip(routes, pool.map(job, routes)))
    if bad := next((t for ok, t in results.values() if not ok), None):
        return 1, panic(bad)
    worst = {r: json.loads((OUT / f"budget-{r}.json").read_text())[0] for r in routes}
    tri = sorted(((int(w["triangles"]["max"]), r) for r, w in worst.items()), reverse=True)
    calls = max((int(w["draw_calls"]["max"]), r) for r, w in worst.items())
    over = [f"{r} {t / 1e6:.2f}" for t, r in tri if t > TRIANGLES]
    text = f"worst {tri[0][0] / 1e6:.2f} of {TRIANGLES / 1e6:.1f} million triangles ({tri[0][1]}), {calls[0]} of {DRAWS} draw calls ({calls[1]})"
    return (1, text + "\nover budget: " + ", ".join(over)) if over or calls[0] > DRAWS else (0, text)


def popping(pick):
    flights = pick.split(",") if pick else "lowland ascent descent transfer pillars above".split()
    job = lambda r: run(f"popping-{r}", [LAB, "continuity", f"route={r}", "hz=3", "width=384", "events=2", "moments=0", f"min={CLEAR}", f"out={OUT / 'popping'}"], LP_NUM_THREADS="1")
    shutil.rmtree(OUT / "popping", ignore_errors=True)
    with concurrent.futures.ThreadPoolExecutor(min(4, os.cpu_count() or 1)) as pool:
        results = dict(zip(flights, pool.map(job, flights)))
    if bad := next((t for ok, t in results.values() if not ok), None):
        return 1, panic(bad)
    found = [(float(v), kind, r, t, cause, wide) for r, (_, text) in results.items()
             for kind, v, t, cause, wide in re.findall(r"(pop|swim) ([\d.]+)@([\d.]+) (\S+) ([\d.]+)", text)]
    pops = sorted((f for f in found if f[1] == "pop" and f[0] >= CLEAR), reverse=True)
    lines = [f"{r} {t} s: {cause}, strength {v:.0f}, {wide} degrees wide, out/check/popping/{r}-{t}.png" for v, _, r, t, cause, wide in pops[:4]]
    return 0, "\n".join([f"{len({f[2] for f in pops})} of {len(flights)} flights have clear pops" + (", the worst:" if pops else "")] + lines)


def web(full):
    ok, text = run("web", ["cargo", "check", "--target", "wasm32-unknown-unknown", "-p", "pvu-web", "--message-format", "short"])
    if not ok:
        if "can't find crate for `core`" in text:
            return 2, "not checked: rustup target add wasm32-unknown-unknown"
        return 1, compiler_errors(text)
    if not full:
        return 0, "compiles (to run it in a browser: check.py web)"
    missing = [t for t in ("wasm-bindgen", "node") if not shutil.which(t)]
    if missing:
        return 2, f"compiles, but was not run: {' and '.join(missing)} missing, see README.md"
    ok, text = run("web-build", ["sh", "scripts/build-web.sh"])
    if not ok:
        return 1, "build failed\n" + compiler_errors(text)
    ok, text = run("web-smoke", ["node", "tests/web-smoke.mjs"])
    bad = "\n".join(l for l in text.split("\n") if l and not l.startswith("ok"))
    return (0, f"runs in the browser, {len(re.findall('^ok', text, re.M))} checks") if ok else (1, short(bad))


def main():
    p = argparse.ArgumentParser(usage=__doc__, add_help=False)
    p.add_argument("what", nargs="*")
    p.add_argument("--views", default="")
    p.add_argument("--variant", default="")
    p.add_argument("--vs", default="")
    p.add_argument("--route", default="")
    p.add_argument("--rows", type=int, default=3)
    p.add_argument("-h", "--help", action="store_true")
    a = p.parse_args()
    if a.help:
        return print(__doc__)
    if a.what == ["map"]:
        for name, (files, packages, views) in ASPECTS.items():
            print(f"{name}: {' '.join(files).replace(SHADERS, 'shaders/').replace('crates/', '')}\n    tests {' '.join(packages) or '-'}; views {views or '-'}")
        return print("Files listed nowhere count as shared. Shaders are in crates/render/shaders, the rest in crates/.")
    known = [*ASPECTS, "all", "budget", "popping"]
    if bad := [w for w in a.what if w not in known]:
        sys.exit(f"unknown: {' '.join(bad)}. There are {' '.join(known)} map")
    OUT.mkdir(parents=True, exist_ok=True)

    main_ref = next((r for r in ("origin/main", "main") if git("rev-parse", "--verify", "-q", r)), "HEAD")
    base = git("rev-parse", "--verify", "-q", (a.vs if a.vs not in ("", "last") else git("merge-base", "HEAD", main_ref) or "HEAD") + "^{commit}")
    if not base:
        sys.exit(f"unknown commit {a.vs}")

    picked = [w for w in a.what if w in ASPECTS]
    if not a.what and (a.views or a.variant):
        everything, packages, views = False, [], VIEWS
    elif not a.what:
        changed = (git("diff", "--name-only", base) or "").split("\n") + (git("ls-files", "--others", "--exclude-standard") or "").split("\n")
        changed = [f for f in changed if f and not any(fnmatch.fnmatch(f, g) for g in NO_CHECK)]
        owner = lambda f: next((n for n, (files, *_) in ASPECTS.items() if any(fnmatch.fnmatch(f, g) for g in files)), "shared")
        picked = list(dict.fromkeys(map(owner, changed)))
        if not picked:
            return print(f"No code changed since {base[:7]}. Use `check.py all` to check everything anyway.")
        say("changed", f"{len(changed)} files: {', '.join(picked) or 'none'}")
        # Without a name given, look everywhere the change could show up, not only where it should.
        everything = bool(set(picked) - {"web"})
        packages, views = (["all"], VIEWS) if everything else ([], [])
    else:
        everything = "all" in a.what
        packages = ["all"] if everything else list(dict.fromkeys(x for w in picked for x in ASPECTS[w][1]))
        shown = {v for w in picked for v in ASPECTS[w][2].split()}
        views = [v for v in VIEWS if everything or v in shown or "all" in shown]
    if a.views:
        views = a.views.split(",")
        if bad := [v for v in views if v not in VIEWS]:
            sys.exit(f"unknown views: {' '.join(bad)}. There are {' '.join(VIEWS)}")

    # The first build of the old version takes a while, so it runs beside the rest.
    pool = concurrent.futures.ThreadPoolExecutor(1)
    waiting = pool.submit(base_views, base, views) if views and not a.variant and a.vs != "last" else None
    native = bool(views or packages or {"all", "budget", "popping"} & set(a.what))
    if native:
        ok, text = build("build")
        if not ok:
            say("build", "failed\n" + compiler_errors(text))
            worse(1)
            return
        if n := len(set(re.findall(r"^\S+:\d+:\d+: warning.*", text, re.M))):
            say("build", f"{n} warnings\n" + short("\n".join(dict.fromkeys(re.findall(r"^\S+:\d+:\d+: warning.*", text, re.M))), 4))

    test_text = ""
    if packages:
        level, text = tests(packages)
        test_text = text
        worse(level)
        say("tests", text)
    if views:
        new, prev = OUT / "new", OUT / "last"
        for v in views:
            for ext in ("png", "txt"):
                if (new / f"{v}.{ext}").exists():
                    prev.mkdir(exist_ok=True)
                    (new / f"{v}.{ext}").replace(prev / f"{v}.{ext}")
        error = draw(LAB, new, views)
        old, old_error = waiting.result() if waiting else (None, None)
        against = base[:7]
        if a.vs == "last":
            old, against = prev, "the last run"
        if a.variant and not error:
            old, new, against = new, OUT / "variant", "the default"
            error = draw(LAB, new, views, a.variant)
        if error:
            level, text = (2 if "no graphics adapter" in error else 1), error
        elif old_error:
            level, text = 2, f"drawn, but not compared with {against}: {old_error}"
        else:
            level, text = look(views, old, new, against, a.rows)
        worse(level)
        say("look", "failed for the same reason" if level == 1 and text in test_text else text)
    if {"all", "budget"} & set(a.what):
        level, text = budget()
        worse(level)
        say("budget", text)
    if "popping" in a.what:
        level, text = popping(a.route)
        worse(level)
        say("popping", text)
    if everything or "web" in picked:
        level, text = web("web" in picked or "all" in a.what)
        worse(level)
        say("web", text)


if __name__ == "__main__":
    main()
    if (OUT / "build.log").exists() and len(sys.argv) < 2 or any(w not in ("map", "-h", "--help") for w in sys.argv[1:]):
        print(f"{['PASSED', 'FAILED', 'INCOMPLETE'][status]} in {time.time() - started:.0f} s. Logs: out/check")
    sys.exit(status)
