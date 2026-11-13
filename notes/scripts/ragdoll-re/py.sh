#!/bin/sh
# run a python RE snippet with the pefile/capstone python, from this folder
cd "$(dirname "$0")" && "${PYTHON:-python}" -c "import sys; sys.path.insert(0,'.'); exec(open(sys.argv[1]).read())" "$@"
