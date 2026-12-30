import { expect, test } from '@playwright/test';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';

const require = createRequire(import.meta.url);
const component = 'mosaic-pkg-toolkit/src/Button';
const stories = {
  small: { name: 'Size sm', font: '13px', padding: '6px' },
  medium: { name: 'Size md', font: '14px', padding: '8px' },
  large: { name: 'Size lg', font: '18px', padding: '12px' },
};

const runtime = new Map([
  ['/react@18/umd/react.development.js', join(dirname(require.resolve('react/package.json')), 'umd/react.development.js')],
  ['/react-dom@18/umd/react-dom.development.js', join(dirname(require.resolve('react-dom/package.json')), 'umd/react-dom.development.js')],
  ['/@babel/standalone/babel.min.js', require.resolve('@babel/standalone/babel.min.js')],
]);

async function installBrowserRuntime(page, libraries) {
  await page.route('https://unpkg.com/**', async route => {
    const localFile = libraries.get(new URL(route.request().url()).pathname);
    if (!localFile) {
      await route.abort('failed');
      return;
    }
    await route.fulfill({ path: localFile, contentType: 'application/javascript' });
  });
}

function buttonPreview(page, backend) {
  return {
    async open(story) {
      const response = await page.goto(`/preview/${backend}/${component}/${encodeURIComponent(story)}`);
      expect(response?.status()).toBe(200);
      const button = page.getByRole('button', { name: story, exact: true });
      await expect(button).toBeVisible();
      await page.evaluate(() => {
        window.buttonActions = [];
        document.addEventListener('mosaic:click', event => window.buttonActions.push(event.detail.type));
      });
      return button;
    },
    actions() {
      return page.evaluate(() => window.buttonActions);
    },
  };
}

for (const backend of ['webcomponent', 'react']) {
  test.describe(backend, () => {
    test.beforeEach(async ({ page }) => installBrowserRuntime(page, runtime));

    test('exposes an enabled Button and emits one activation', async ({ page }) => {
      const preview = buttonPreview(page, backend);
      const button = await preview.open('Primary');
      await expect(button).toBeEnabled();
      await button.click();
      await expect.poll(preview.actions).toEqual(['click']);
    });

    test('exposes the disabled Button without dispatching', async ({ page }) => {
      const preview = buttonPreview(page, backend);
      const button = await preview.open('Disabled');
      await expect(button).toBeDisabled();
      await button.click({ force: true });
      expect(await preview.actions()).toEqual([]);
    });

    test('renders distinct small, medium and large sizes', async ({ page }) => {
      const preview = buttonPreview(page, backend);
      let previousHeight = 0;
      for (const story of Object.values(stories)) {
        const button = await preview.open(story.name);
        await expect(button).toHaveCSS('font-size', story.font);
        await expect(button).toHaveCSS('padding-top', story.padding);
        const bounds = await button.boundingBox();
        expect(bounds?.height).toBeGreaterThan(previousHeight);
        previousHeight = bounds.height;
      }
    });
  });
}

test('reports a missing React browser runtime instead of a blank pane', async ({ page }) => {
  const runtimeWithoutBabel = new Map(runtime);
  runtimeWithoutBabel.delete('/@babel/standalone/babel.min.js');
  await installBrowserRuntime(page, runtimeWithoutBabel);
  await page.goto(`/preview/react/${component}/Primary`);
  await expect(page.getByText('Could not load the React preview runtime.', { exact: true })).toBeVisible();
});
