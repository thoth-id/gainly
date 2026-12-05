#!/bin/sh
# Check branding, configure, build, sign and test. Run from anywhere.
# Needs cmake from mise (only cmake is installed, not the other pinned tools). Output: build/<driver_bundle_name>
set -eu
cd "$(dirname "$0")"
python3 ../../../scripts/brand.py --check
TEAM=$(python3 ../../../scripts/signing.py team_id)
IDENTITY=$(python3 ../../../scripts/signing.py identity)
mise exec cmake -- cmake -S . -B build -DCMAKE_BUILD_TYPE=Release -DTEAM_ID="$TEAM" -DCODESIGN_ID="$IDENTITY"
mise exec cmake -- cmake --build build -j
mise exec cmake -- ctest --test-dir build --output-on-failure
