; A counterexample would be an admitted scan exceeding the readable stack
; bound or a frame word admitted by the walker whose address is outside that
; span. Use widened arithmetic independently of the machine-word checks.
(set-logic QF_BV)
(declare-const low (_ BitVec 64))
(declare-const sp (_ BitVec 64))
(declare-const base (_ BitVec 64))
(declare-const fp (_ BitVec 64))
(declare-const offset (_ BitVec 64))
(define-fun wide ((word (_ BitVec 64))) (_ BitVec 66)
  ((_ zero_extend 2) word))
(define-fun in-stack () Bool
  (and (bvule low sp) (bvult sp base) (= ((_ extract 2 0) sp) #b000)))
(define-fun admitted () Bool
  (and in-stack (bvule (bvsub base sp) #x0000000010000000)))
(define-fun word-start () (_ BitVec 66) (bvadd (wide fp) (wide offset)))
(define-fun word-end () (_ BitVec 66) (bvadd word-start (_ bv8 66)))
(define-fun read-word () Bool
  (and (bvule sp fp) (bvult fp base)
       (bvule word-end (wide #xffffffffffffffff))
       (bvule ((_ extract 63 0) word-end) base)))
(assert (or
  (not (= admitted
    (and in-stack (bvule (bvsub (wide base) (wide sp)) (_ bv268435456 66)))))
  (and admitted read-word
    (or (bvult word-start (wide sp))
        (bvugt word-end (wide base))
        (bvule word-end word-start)))))
(check-sat)
