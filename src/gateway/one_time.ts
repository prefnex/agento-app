/**
 * Values the server shows once: the second factor's setup, its recovery
 * codes and a Telegram link code. The site carries them in one response.
 * Here a live update can redraw the page while the user still reads them,
 * so they stay until they leave the screen.
 */
interface TwoFactorSetup {
  manualSecret: string;
  qrSvg: string;
}
interface LinkCode {
  code: string;
  expiresAt: string;
}

function isOnScreen(text: string): boolean {
  return document.body.textContent?.includes(text) ?? false;
}

class OneTime {
  private setup: TwoFactorSetup | null = null;
  private codes: string[] | null = null;
  private linkCode: LinkCode | null = null;
  private isNew = false;

  showSetup({ qrSvg, manualSecret }: TwoFactorSetup): void {
    this.forget();
    this.setup = { qrSvg, manualSecret };
    this.isNew = true;
  }

  showRecoveryCodes(codes: string[]): void {
    this.forget();
    this.codes = codes;
    this.isNew = true;
  }

  showLinkCode(code: LinkCode): void {
    this.forget();
    this.linkCode = code;
  }

  forget(): void {
    this.setup = null;
    this.codes = null;
    this.linkCode = null;
  }

  security() {
    if (!this.isNew) {
      if (this.setup && !isOnScreen(this.setup.manualSecret)) {
        this.setup = null;
      }
      if (this.codes && !isOnScreen(this.codes[0])) {
        this.codes = null;
      }
    }
    this.isNew = false;
    return { twoFactorSetup: this.setup, twoFactorRecoveryCodes: this.codes };
  }

  channels() {
    if (this.linkCode && Date.parse(this.linkCode.expiresAt) <= Date.now()) {
      this.linkCode = null;
    }
    return { telegramLinkCode: this.linkCode };
  }
}

export const oneTime = new OneTime();
