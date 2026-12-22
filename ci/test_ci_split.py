#!/usr/bin/env python3
"""The host gates run as parallel CI jobs; this pins that the split lost no gate.

`make check` is `check-cargo` (lint, default unit pass, hostsim unit pass, the ci/ self-tests that
drive cargo) plus `check-python`. CI used to run it as one job and now runs the pieces as four
jobs, so a gate can be dropped in exactly two new ways: it ends up in no cargo target, or CI stops
calling the target it is in. Both are silent (everything stays green), so both are pinned here:

* the Makefile's `check-cargo` is the serial union of the three `check-cargo-*` targets and adds no
  gate of its own;
* each cargo gate lives in exactly ONE of the three, and in the one the CI job for it runs;
* ci.yml has a job per target, an aggregator under the old job name that needs all of them and
  does not skip when one fails, and SDL only where a test binary links.

Text-level on purpose (no YAML library on a stock runner): the files are ours and regular.
"""
from __future__ import annotations

import os
import re
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MAKEFILE = (ROOT / "Makefile").read_text().splitlines()
CI = (ROOT / ".github/workflows/ci.yml").read_text()

CARGO_TARGETS = ["check-cargo-lint", "check-cargo-unit-default", "check-cargo-unit-hostsim"]
# job id -> the make target it must run
JOBS = {
    "host-lint": "check-cargo-lint",
    "host-unit-default": "check-cargo-unit-default",
    "host-unit-hostsim": "check-cargo-unit-hostsim",
    "host-python": "check-python",
}
AGGREGATOR_NAME = "host checks (NOT a device gate)"


def rule(target):
    """(prerequisites, recipe lines without comments) of a Makefile target."""
    start = next(i for i, line in enumerate(MAKEFILE) if line.startswith(target + ":"))
    prereqs = MAKEFILE[start].split(":", 1)[1].split()
    recipe = []
    for line in MAKEFILE[start + 1:]:
        if line and not line.startswith(("\t", "#")):
            break
        if line.startswith("\t") and not line.lstrip("\t").startswith("@#"):
            recipe.append(line)
    return prereqs, "\n".join(recipe)


# Each cargo gate, as a regex over a target's whole (comment-free) recipe, and the one target that
# owns it. `lint` is a prerequisite rather than a recipe line, handled separately.
GATES = {
    "check-cargo-lint": [r"cargo \+\$\(RUST_NIGHTLY\) check --lib --tests -p nativejelly-modules -p nj_base -p nj_machine -p nj_platform -p nj_gfx -p nj_net --features lab-diagnostics"],
    "check-cargo-unit-default": [
        r"cargo \+\$\(RUST_NIGHTLY\) test --lib -p nativejelly-modules -p nj_base -p nj_machine -p nj_platform -p nj_gfx -p nj_net\n",
        r"ci/test_storage_service_package\.py",
        r"test -p nativejelly-storage --bin nativejelly-storage",
        r"ci/test_storage_package_isolated\.py",
        r"ci/test_no_host_staticlib\.py",
        r"ci/test_build_not_always_dirty\.py",
    ],
    "check-cargo-unit-hostsim": [r"cargo \+\$\(RUST_NIGHTLY\) test --lib -p nativejelly-modules -p nj_base -p nj_machine -p nj_platform -p nj_gfx -p nj_net --features hostsim"],
}


def job_blocks(workflow=CI):
    jobs_at = workflow.index("\njobs:\n")
    text = workflow[jobs_at:]
    parts = re.split(r"^  ([a-z][a-z0-9-]*):\n", text, flags=re.M)
    return dict(zip(parts[1::2], parts[2::2]))


class CheckCargoIsTheUnion(unittest.TestCase):
    def test_check_cargo_runs_the_three_targets_in_order_and_nothing_else(self):
        prereqs, recipe = rule("check-cargo")
        self.assertEqual(prereqs, [])
        called = re.findall(r"check-cargo-[a-z-]+", recipe)
        self.assertEqual(called, CARGO_TARGETS)
        # nothing but those three sub-make lines: a gate added HERE would run locally and in no CI job
        self.assertEqual(len(recipe.splitlines()), len(CARGO_TARGETS), recipe)

    def test_lint_is_a_prerequisite_of_the_lint_target_only(self):
        for target in CARGO_TARGETS:
            prereqs, _ = rule(target)
            self.assertEqual(prereqs, ["lint"] if target == "check-cargo-lint" else [], target)

    def test_each_cargo_gate_lives_in_exactly_one_target(self):
        recipes = {t: rule(t)[1] + "\n" for t in CARGO_TARGETS}
        for owner, patterns in GATES.items():
            for pattern in patterns:
                holders = [t for t, recipe in recipes.items() if re.search(pattern, recipe)]
                self.assertEqual(holders, [owner], f"{pattern!r} must be run by {owner} alone")

    def test_the_unlocked_branches_are_unchanged(self):
        _, recipe = rule("check-unlocked")
        self.assertIn("check-cargo", recipe)
        self.assertIn("check-python", recipe)


class CiRunsEveryTarget(unittest.TestCase):
    def test_each_job_runs_its_target(self):
        blocks = job_blocks()
        for job, target in JOBS.items():
            self.assertIn(job, blocks, f"ci.yml lost the {job} job")
            self.assertRegex(blocks[job], rf"make {re.escape(target)}(?![\w-])",
                             f"{job} must run `make {target}`")

    def test_every_target_is_run_by_exactly_one_job(self):
        blocks = job_blocks()
        for target in [*CARGO_TARGETS, "check-python"]:
            runners = [job for job, block in blocks.items()
                       if re.search(rf"make {re.escape(target)}(?![\w-])", block)]
            self.assertEqual(len(runners), 1, f"{target} runs in {runners}")

    def test_aggregator_keeps_the_old_name_and_cannot_be_skipped_green(self):
        block = job_blocks()["host-checks"]
        self.assertIn(f"name: {AGGREGATOR_NAME}", block)
        needs = re.search(r"^    needs: \[([^\]]*)\]", block, flags=re.M)
        self.assertIsNotNone(needs)
        self.assertEqual(sorted(n.strip() for n in needs.group(1).split(",")), sorted(JOBS))
        self.assertRegex(block, re.compile(r"^    if: always\(\)", re.M), "a job that needs a failed job is skipped, and a skip is not red")
        for job in JOBS:
            self.assertIn(f"needs.{job}.result", block)
        self.assertIn("exit 1", block)

    def test_sdl_is_installed_only_where_a_test_binary_links(self):
        blocks = job_blocks()
        for job in ("host-unit-default", "host-unit-hostsim"):
            self.assertRegex(blocks[job], r'sdl: "true"', f"{job} links a host test binary")
        for job in ("host-lint", "host-python"):
            self.assertNotIn("sdl:", blocks[job], f"{job} links nothing; the apt step is minutes on a noisy runner")

    def test_one_job_name_per_job(self):
        names = re.findall(r"^    name: (.*)$", CI, flags=re.M)
        self.assertEqual(len(names), len(set(names)), names)


class PublicationIsOptIn(unittest.TestCase):
    def workflow(self, name):
        return (ROOT / ".github/workflows" / name).read_text()

    def test_release_writes_require_opt_in_and_manual_dispatch(self):
        jobs = job_blocks(self.workflow("release.yml"))
        for job in ("prepare", "build", "publish"):
            condition = re.search(r"^    if: (.+)$", jobs[job], flags=re.M).group(1)
            self.assertIn("vars.JELLYNATIVE_PUBLISH_RELEASES == 'true'", condition)
            self.assertIn("github.event_name == 'workflow_dispatch'", condition)

    def test_v1_requires_the_accepted_package_on_dispatch(self):
        guard = job_blocks(self.workflow("release.yml"))["guard"]
        script = textwrap.dedent(guard.split("        run: |\n", 1)[1].split("\n      - ", 1)[0])
        script = script.replace("${{ needs.prepare.outputs.line }}", "")
        cases = (
            ("workflow_dispatch", "v1.0.0", "v1.0.0", "", "", False),
            ("workflow_dispatch", "v1.0.0", "v1.0.0", "123", "", False),
            ("workflow_dispatch", "v1.0.0", "v1.0.0", "123", "a" * 64, True),
            ("workflow_dispatch", "v1.0.0", "", "123", "a" * 64, False),
            ("workflow_dispatch", "v1.1.0", "v1.1.0", "", "", True),
            ("push", "v1.0.0", "", "", "", True),
        )
        for event, tag, rebuild, run_id, digest, allowed in cases:
            with self.subTest(event=event, tag=tag, rebuild=rebuild, run_id=run_id, digest=digest):
                with tempfile.TemporaryDirectory() as tmp:
                    output = Path(tmp) / "outputs"
                    env = dict(os.environ, GITHUB_OUTPUT=str(output), GITHUB_EVENT_NAME=event,
                               REQUESTED_TAG=tag, REBUILD_TAG=rebuild,
                               CANDIDATE_RUN_ID=run_id, CANDIDATE_IPK_SHA256=digest)
                    result = subprocess.run(["bash", "-c", script], env=env,
                                            capture_output=True, text=True)
                    self.assertEqual(result.returncode == 0, allowed, result.stdout + result.stderr)
                    if allowed:
                        self.assertEqual(output.read_text().splitlines(), [f"tag={tag}", "line=main"])
                    else:
                        self.assertFalse(output.exists())

    def test_v1_prepare_stops_before_writing_refs(self):
        prepare = job_blocks(self.workflow("release.yml"))["prepare"]
        step = prepare.split("      - name: Bump the version and tag it\n", 1)[1]
        script = textwrap.dedent(step.split("        run: |\n", 1)[1].split("\n      - ", 1)[0])
        # The bump reports 1.0.0 whether the maintainer picks major or types an explicit version.
        # No real git operation runs inside this test.
        stubs = '''python3() { if [[ $2 = --current ]]; then echo 1.0.0; fi; }
git() { echo "unexpected git operation: $*"; exit 99; }
'''
        result = subprocess.run(["bash", "-c", stubs + script],
                                env=dict(os.environ, LINE="main", VERSION_SPEC="major"),
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("requires promotion of the accepted IPK", result.stdout)

    def test_published_title_preserves_the_accepted_v1_note_and_checks_version(self):
        publish = job_blocks(self.workflow("release.yml"))["publish"]
        step = publish.split("      - name: Render the release body from the committed note", 1)[1]
        script = textwrap.dedent(
            step[step.index('          title_line='):step.index('          echo "title=$title"')]
        )
        cases = (
            ("v1.0.0", "# JellyNative 1.0.0", "v1.0.0 — JellyNative stable release"),
            ("v1.1.0", "# v1.1.0 — New features", "v1.1.0 — New features"),
            ("v1.1.0", "# JellyNative 1.0.0", None),
            ("v1.0.0", "# JellyNative 1.1.0", None),
            ("v1.1.0", "# v1.0.0 — Previous", None),
        )
        for tag, heading, expected in cases:
            with self.subTest(tag=tag, heading=heading), tempfile.TemporaryDirectory() as tmp:
                dist = Path(tmp) / "dist"
                dist.mkdir()
                (dist / "body-full.md").write_text(heading + "\n")
                result = subprocess.run(
                    ["bash", "-c", "set -euo pipefail\n" + script + '\nprintf "%s\\n" "$title"'],
                    cwd=tmp, env=dict(os.environ, tag=tag, note="release note"),
                    capture_output=True, text=True,
                )
                self.assertEqual(result.returncode == 0, expected is not None, result.stdout + result.stderr)
                if expected is not None:
                    self.assertEqual(result.stdout.strip(), expected)

    def test_release_audits_use_the_checked_out_source_commit(self):
        publish = job_blocks(self.workflow("release.yml"))["publish"]
        self.assertIn('commit=$(git rev-parse HEAD)', publish)
        self.assertIn('echo "source_commit=$commit" >> "$GITHUB_OUTPUT"', publish)
        for name in ("Generate the release audit from the built artifact", "Commit the completed audit to its line"):
            with self.subTest(step=name):
                step = publish.split(f"      - name: {name}\n", 1)[1].split("\n      - ", 1)[0]
                self.assertIn("RELEASE_SOURCE_COMMIT: ${{ steps.render.outputs.source_commit }}", step)
                self.assertIn('--commit "$RELEASE_SOURCE_COMMIT"', step)

    def test_nightly_dry_policy(self):
        workflow = self.workflow("nightly.yml")
        self.assertRegex(workflow, r"(?s)dry_run:.*?type: boolean\n        default: true")
        plan = job_blocks(workflow)["plan"]
        self.assertIn("github.event_name != 'schedule' || vars.JELLYNATIVE_PUBLISH_NIGHTLIES == 'true'", plan)
        step = plan.split("      - id: dry\n", 1)[1].split("\n      - ", 1)[0]
        script = textwrap.dedent(step.split("        run: |\n", 1)[1])
        for event, dry_run, enabled, want in (
            ("pull_request", "", "true", True),
            ("workflow_dispatch", "false", "", True),
            ("workflow_dispatch", "true", "true", True),
            ("workflow_dispatch", "false", "true", False),
            ("schedule", "", "true", False),
        ):
            with self.subTest(event=event, dry_run=dry_run, enabled=enabled):
                with tempfile.TemporaryDirectory() as tmp:
                    output = Path(tmp) / "outputs"
                    env = dict(os.environ, GITHUB_OUTPUT=str(output), EVENT_NAME=event,
                               DRY_RUN=dry_run, PUBLISH_NIGHTLIES=enabled)
                    subprocess.run(["bash", "-e", "-c", script], env=env, check=True)
                    self.assertEqual(output.read_text().strip(), f"dry={str(want).lower()}")

    def test_pages_and_public_metric_writes_require_separate_opt_ins(self):
        pages = job_blocks(self.workflow("pages.yml"))
        self.assertIn("if: vars.JELLYNATIVE_PUBLISH_PAGES == 'true'", pages["deploy"])
        metrics = job_blocks(self.workflow("ci-metrics.yml"))["record"]
        self.assertIn("if: vars.JELLYNATIVE_PUBLISH_CI_METRICS == 'true' &&", metrics)

    def test_package_workflow_uses_empty_telemetry_credentials(self):
        workflow = self.workflow("build-package.yml")
        for name in ("NJ_SENTRY_DSN", "NJ_POSTHOG_KEY", "NJ_SENTRY_DSN_DEV", "NJ_POSTHOG_KEY_DEV"):
            self.assertIn(f"{name}: ''", workflow)
        self.assertNotIn("sentry/cli", workflow)
        self.assertNotIn("SENTRY_AUTH_TOKEN", workflow)



if __name__ == "__main__":
    unittest.main()
