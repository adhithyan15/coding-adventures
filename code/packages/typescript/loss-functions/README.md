# Loss Functions (TypeScript)

Pure mathematical loss functions and their derivatives for machine learning (`mse`, `mae`, `bce`, `cce`, `mseDerivative`, `maeDerivative`, `bceDerivative`, `cceDerivative`).

## Usage

```typescript
import { mse, mae, bce, cce } from "./src/loss_functions";

const err = mse([1.0, 0.0], [0.9, 0.1]);
```

## Build & Test

```bash
npm ci --prefix ../test-bootstrap --silent
npm run build --prefix ../test-bootstrap
npm ci --silent
npm run build
npm test
```
