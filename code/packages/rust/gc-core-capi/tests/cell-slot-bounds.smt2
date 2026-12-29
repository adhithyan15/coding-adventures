; Prove the native 64-bit slot admission matches the complete byte interval.
; Widen before multiplying so the reference expression cannot overflow.
(set-logic QF_BV)
(declare-const size (_ BitVec 64))
(declare-const index (_ BitVec 64))
(define-fun nonnegative () Bool (bvsge index (_ bv0 64)))
(define-fun admitted () Bool
  (and nonnegative (bvult index (bvlshr size (_ bv3 64)))))
(define-fun end-offset () (_ BitVec 68)
  (bvmul (bvadd ((_ zero_extend 4) index) (_ bv1 68)) (_ bv8 68)))
(define-fun fits () Bool
  (and nonnegative (bvule end-offset ((_ zero_extend 4) size))))
(assert (xor admitted fits))
(check-sat)
