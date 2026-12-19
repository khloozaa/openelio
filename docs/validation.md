# Validation

A CFD tool is only as trustworthy as its validation. This file is where results are recorded.
**Nothing below is a validated result until you run the case and fill in the table.**

## Rules
1. Record the exact settings (they are saved in `yourcfd.json`), the OpenFOAM version and the date.
2. Cite the reference source for every comparison number.
3. Run at least three mesh levels and report how the result changes (grid convergence).

## Case 1: lid-driven cavity, Re = 100 (laminar)
Compare with Ghia, Ghia and Shin, *J. Comput. Phys.* 48 (1982), Table I.

1. Cavity demo tab, press **Preset: Ghia benchmark (Re = 100)**, then **Run**.
2. Cavity results tab shows the centre-line u profile against the paper's points and an RMS error.
3. Repeat with 32, 64 and 128 cells per side.

> The reference table in `src/validation.rs` was typed in from memory.
> **Check every value against the paper before you publish.**

| Cells per side | RMS error | Date | OpenFOAM version |
|---|---|---|---|
| 32 | | | |
| 64 | | | |
| 128 | | | |

## Case 2: sphere drag
Use the example sphere (diameter 1 m). Set the inlet speed to get the Reynolds number you want:
`Re = U * D / nu`.

Important: the sphere has a **drag crisis**. As far as I know, Cd is roughly 0.4 to 0.5 for
Re between about 1e3 and 2e5, drops sharply near Re of about 3e5, and stays much lower
beyond it. A fully turbulent RANS model (k-omega SST with wall functions) can miss the
subcritical value. **Look up a published Cd-versus-Re curve** (for example Schlichting,
*Boundary-Layer Theory*, or Achenbach, *J. Fluid Mech.* 54, 1972) and record what you read,
with the source. Do not rely on numbers quoted from memory, including these.

| Re | Cd (yourcfd) | Cells | Cd (reference) | Source |
|---|---|---|---|---|
| | | | | |

## Case 3 (planned)
Turbulent channel or flat-plate skin friction against an analytic or tabulated result.
