Keep artifact export working when the sum of three finite seed validation MAEs
overflows. Compute the exact mean before rounding in that case and preserve
ordinary selection and canonical artifact bytes.
