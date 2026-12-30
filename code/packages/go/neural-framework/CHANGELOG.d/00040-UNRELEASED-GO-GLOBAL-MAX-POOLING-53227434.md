## Unreleased — Go global max pooling

- Add bounded CPU global max pooling for one feature map, with a first-index tie rule and a detached backward gradient.
- Check the selected value and gradient bits against a scalar reference, finite differences and bounded fuzz inputs.
