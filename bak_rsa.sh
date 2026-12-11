#!/bin/bash
. ~/.cargo/env
D=$(ls -d ~/.cargo/registry/src/*/rsa-0.10*/ | tail -1)
grep -n "pub fn\|pub unsafe fn\|cfg(feature" "$D"src/hazmat.rs | head -30
grep -n "unprefixed\|Unprefixed" -r "$D"src | head -12
