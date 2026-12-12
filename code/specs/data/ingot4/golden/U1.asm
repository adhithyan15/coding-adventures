; U1 - hand-assembled carry cases (PF46 section 10.3, Tier A carry instructions).
; There is no Nib source for U1: it exercises CLC, ADD, TCC and CMC directly.
; Expected final state: R2=9 R3=2 R4=1 R5=1, ACC=0, CY=0, halted.
        ORG 0x000
        CLC             ; CY = 0
        LDM 9
        XCH R2          ; R2 = 9, ACC = 0
        LDM 9
        ADD R2          ; 9 + 9 + CY(0) = 18 -> ACC = 2, CY = 1
        XCH R3          ; R3 = 2, ACC = 0, CY stays 1
        TCC             ; ACC = CY = 1, CY = 0
        XCH R4          ; R4 = 1
        CMC             ; CY = 1
        TCC             ; ACC = 1, CY = 0
        XCH R5          ; R5 = 1
        CLC
        CMC             ; CY = 1
        CLC             ; CY = 0
        HLT
