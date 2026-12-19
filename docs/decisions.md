# Design decisions (draft: rewrite each answer in your own words)

Interviewers ask "why". Be ready to answer each of these without looking at the code.

1. **Why a GUI on top of OpenFOAM instead of a new solver?**
   A solver core is quick to write; robust meshing, parallel scaling and validated models take
   years. OpenFOAM already has them, so the value is in the workflow.
2. **Why Rust?** Memory safety, one fast binary, good threads. The solver stays C++.
3. **Why does the runner source OpenFOAM's bashrc?** A GUI app does not inherit the shell
   environment OpenFOAM needs, so the runner starts `bash`, sources it, then runs the commands.
4. **Why a background thread and a channel?** Running the solver on the GUI thread would freeze
   the window. The worker sends messages; the GUI reads them each frame.
5. **Why read patch names after meshing?** snappyHexMesh names the STL patch itself, so boundary
   conditions are written from the real `boundary` file instead of guessing.
6. **Why is the cell count only an estimate?** Refinement depends on geometry; `checkMesh` reports
   the real number.
7. **Why foamToVTK for the viewer?** It gives a plain-text format that Rust can read with no
   OpenFOAM libraries. The cost is large files, hence the 2 GB limit.
8. **What would you test next?** Grid convergence and the validation cases in `docs/validation.md`.

## Questions to practise
- What happens if OpenFOAM crashes in the middle of a run?
- How does the app know the mesh is good enough to solve on?
- What are the limits of the k-omega SST model with wall functions?
