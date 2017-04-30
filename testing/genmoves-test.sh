#!/bin/sh
# Copyright © 2017 Bart Massey
TESTDIR=/tmp/genmoves-tests
rm -rf $TESTDIR
mkdir $TESTDIR
for i in genmoves-tests/*.in
do
    OUT=`basename $i .in`.out
    ../target/debug/woodpieces --genmoves --posn <$i >$TESTDIR/$OUT
    diff genmoves-tests/$OUT $TESTDIR/$OUT
done
