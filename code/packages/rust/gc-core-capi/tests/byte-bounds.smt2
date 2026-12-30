; Counterexample query for the native byte-index arithmetic. The heap lookup
; supplies an exact live allocation base and the number of allocated bytes.
; Use a wider sum to state the allocator's non-wrapping extent invariant
; independently of the machine-width addition performed by the accessor.
(set-logic QF_BV)
(declare-const base (_ BitVec 64))
(declare-const len (_ BitVec 64))
(declare-const index (_ BitVec 64))
(define-fun wide ((value (_ BitVec 64))) (_ BitVec 65) ((_ zero_extend 1) value))
(define-fun end () (_ BitVec 65) (bvadd (wide base) (wide len)))
(define-fun native-accepts () Bool
  (and (bvsge index #x0000000000000000) (bvult index len)))
(define-fun simulator-accepts () Bool (bvult index len))
(define-fun address () (_ BitVec 64) (bvadd base index))
(assert (bvule end (wide #xffffffffffffffff)))
(assert (bvule len #x7fffffffffffffff))
(assert (or
  (not (= native-accepts simulator-accepts))
  (and native-accepts
    (or (bvult (wide address) (wide base))
        (bvuge (wide address) end)
        (not (= (wide address) (bvadd (wide base) (wide index))))))))
(check-sat)
