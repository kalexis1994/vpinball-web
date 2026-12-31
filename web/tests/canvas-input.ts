import { expect, type Locator } from '@playwright/test';

// Read the logical target from the accessibility tree, then send a real
// device event to the canvas. The renderer owns hit testing and activation.
async function target(control: Locator, timeout?: number) {
  await expect(control).toBeVisible({ timeout });
  await expect(control).toBeEnabled({ timeout });
  const box = await control.boundingBox({ timeout });
  if (!box) throw new Error('Control has no bounds');
  const position = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  const canvas = control.page().locator('#playfield');
  return { canvas, position };
}

export async function clickControl(control: Locator, timeout?: number) {
  const { canvas, position } = await target(control, timeout);
  await canvas.click({ position, timeout });
}

export async function tapControl(control: Locator, timeout?: number) {
  const { canvas, position } = await target(control, timeout);
  await canvas.tap({ position, timeout });
}
