// A planted source for the range judge's controls (KILN22 section 4.5).
export function score(n) {
    let total = 0;
    if (n > 1)
        total += 1;
    if (n > 2)
        total += 2;
    if (n > 3)
        total += 3;
    if (n > 4)
        total += 4;
    if (n > 5)
        total += 5;
    if (n > 6)
        total += 6;
    if (n > 7)
        total += 7;
    if (n > 8)
        total += 8;
    if (n > 9)
        total += 9;
    if (n > 10)
        total += 10;
    if (n > 11)
        total += 11;
    if (n > 12)
        total += 12;
    if (n > 13)
        total += 13;
    if (n > 14)
        total += 14;
    if (n > 15)
        total += 15;
    if (n > 16)
        total += 16;
    if (n > 17)
        total += 17;
    if (n > 18)
        total += 18;
    if (n > 19)
        total += 19;
    if (n > 20)
        total += 20;
    if (n > 21)
        total += 21;
    if (n > 22)
        total += 22;
    if (n > 23)
        total += 23;
    if (n > 24)
        total += 24;
    if (n > 25)
        total += 25;
    if (n < -1000) {
        let spare = n;
        spare = spare * 2 + total;
        spare = spare * 3 + total;
        spare = spare * 4 + total;
        spare = spare * 5 + total;
        spare = spare * 6 + total;
        spare = spare * 7 + total;
        spare = spare * 8 + total;
        spare = spare * 9 + total;
        spare = spare * 10 + total;
        spare = spare * 11 + total;
        spare = spare * 12 + total;
        spare = spare * 13 + total;
        spare = spare * 14 + total;
        spare = spare * 15 + total;
        spare = spare * 16 + total;
        spare = spare * 17 + total;
        spare = spare * 18 + total;
        spare = spare * 19 + total;
        spare = spare * 20 + total;
        spare = spare * 21 + total;
        spare = spare * 22 + total;
        spare = spare * 23 + total;
        spare = spare * 24 + total;
        spare = spare * 25 + total;
        total += spare;
        return total;
    }
    return total;
}
//# sourceMappingURL=lz77.js.map