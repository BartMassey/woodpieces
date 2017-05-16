#!/bin/sh
# Copyright © 2017 Bart Massey
TESTDIR=/tmp/genmoves-tests
rm -rf $TESTDIR
mkdir $TESTDIR
N=0
for i in genmoves-tests/*.in
do
    OUT=`basename $i .in`.out
    ../target/debug/woodpieces --genmoves --posn <$i >$TESTDIR/$OUT
    diff genmoves-tests/$OUT $TESTDIR/$OUT
    N=`expr $N + 1`
done
echo "$N tests run"
