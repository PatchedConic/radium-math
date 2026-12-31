# Golden documents

Each `.golden` file here is a calculation with known answers. `cargo test -p radium-core --test golden` calculates every file and compares the results (ACC-02, MNT-07).

**Format.** One math region per line, in the text syntax of plan Section 12. An expected result follows `=>`:

```text
# Source: where the problem and its answer come from
F:=1000{lbf}
F= => 4448.2216152605{N}
F≥1{kN} => pass
```

- A numerator or denominator with a power, subscript or unit needs parentheses: `(d^2)/4`, `1/(2{m})`.
- Every evaluation and check needs an expected result: a number with its unit, `pass` or `fail`. A definition may have one.
- A result must agree to a relative error of 1e-12, or be exactly zero where zero is expected.
- Every file starts with a `# Source:` line. Other lines that start with `#` are comments.

**Expected values** come from an independent calculation to at least 15 significant digits, never from Radium Notebook itself (plan Section 9). For a problem from a past analysis, compare them with the original report as well.
