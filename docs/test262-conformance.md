# Test262 conformance report

Pinned Test262 revision: `5ef1e5723be95296f36afb0386676fed0205869c`

The applicable-corpus gate evaluates every discovered test after applying the
checked, accountable exclusions in
`jit/tests/fixtures/test262-exclusions.json`, the pinned QuickJS
`test262.conf`, and exact paths in the pinned `test262_errors.txt` baseline.

## 2026-12-23 full run

Linux x86_64, quickjs-jit 0.15.3 (`3768ea7`) with the runner fixes made in the
same change as this section.

| Mode | Files discovered | Variants | Passed | Accountable skips | Failed |
| --- | ---: | ---: | ---: | ---: | ---: |
| Interpreter | 53,575 | 102,912 | 81,626 | 21,286 | 0 |
| Automatic JIT | 53,575 | 102,912 | 81,626 | 21,286 | 0 |

The `(path, variant)` outcomes were identical between the two modes.

## 2026-08-31 full run

Commit: `fee96bb02b6cb11fd07226a77a6e00fb3ca9124a`, Test262 revision
`d5e73fc8d2c663554fb72e2380a8c2bc1a318a33`

| Mode | Files discovered | Variants | Passed | Accountable skips | Failed |
| --- | ---: | ---: | ---: | ---: | ---: |
| Interpreter | 53,169 | 102,117 | 80,371 | 21,746 | 0 |
| Automatic JIT | 53,169 | 102,117 | 80,371 | 21,746 | 0 |

The sorted `(path, variant, status, skip_reason)` tuples were identical between
the two modes. Machine-readable reports are generated at
`target/jit-test262/interpreter-full-final.json` and
`target/jit-test262/automatic-full-final.json`.

Run either complete mode with:

```sh
scripts/run-jit-test262.sh interpreter target/jit-test262/interpreter-full-final.json
scripts/run-jit-test262.sh automatic target/jit-test262/automatic-full-final.json
```

Compare the complete result sets with:

```sh
jq -s '((.[0].cases | map({path,variant,status,skip_reason}) | sort_by(.path,.variant)) == (.[1].cases | map({path,variant,status,skip_reason}) | sort_by(.path,.variant)))' target/jit-test262/interpreter-full-final.json target/jit-test262/automatic-full-final.json
```
