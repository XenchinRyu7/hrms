import { test, expect } from "@playwright/test";

test.describe("Login Embed & Query Parameter Autofill", () => {
  test("pre-fills email and password from URL query parameters", async ({
    page,
  }) => {
    await page.goto("/login?email=demo@ethereal.hr&password=testpassword123");

    const emailInput = page.locator('input[type="email"]');
    const passwordInput = page.locator('input[type="password"]');

    await expect(emailInput).toHaveValue("demo@ethereal.hr");
    await expect(passwordInput).toHaveValue("testpassword123");
  });

  test("auto-submits when auto=true is passed with valid credentials", async ({
    page,
  }) => {
    await page.goto(
      "/login?email=admin@ethereal.hr&password=password123&auto=true",
    );

    // Should redirect to dashboard
    await page.waitForURL((url) => url.pathname === "/", { timeout: 10000 });
    await expect(page.getByText(/Welcome back/i).first()).toBeVisible({
      timeout: 10000,
    });
    // Normal user must NOT have sandbox mode badge or reset button
    await expect(page.getByText("Sandbox Mode")).toHaveCount(0);
  });

  test("pre-fills credentials via window.postMessage", async ({ page }) => {
    await page.goto("/login");

    const emailInput = page.locator('input[type="email"]');
    const passwordInput = page.locator('input[type="password"]');
    await expect(emailInput).toBeVisible();

    await page.evaluate(() => {
      window.postMessage(
        {
          type: "HRMS_PREFILL_LOGIN",
          email: "postmessage@ethereal.hr",
          password: "postmessagepass",
        },
        "*",
      );
    });

    await expect(emailInput).toHaveValue("postmessage@ethereal.hr");
    await expect(passwordInput).toHaveValue("postmessagepass");
  });

  test("logs in with sandbox admin credentials and displays Sandbox Mode badge", async ({
    page,
  }) => {
    await page.goto(
      "/login?email=sandbox.admin@ethereal.com&password=SandboxEth2k27&auto=true",
    );

    await page.waitForURL((url) => url.pathname === "/", { timeout: 10000 });
    await expect(page.getByText("Sandbox Mode")).toBeVisible({
      timeout: 10000,
    });
  });
});
