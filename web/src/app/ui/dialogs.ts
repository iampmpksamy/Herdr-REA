import { ChangeDetectionStrategy, Component, inject, input, output, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Notices } from '../core/notices';
import { Autofocus } from './autofocus';
import { StepUp } from '../core/stepup';

/** The step-up password prompt (`403 reauth_required`). The password is never stored. */
@Component({
  selector: 'rea-stepup-dialog',
  imports: [FormsModule, Autofocus],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @if (step.prompt(); as p) {
      <div class="dialog-backdrop">
        <form class="dialog" role="dialog" aria-label="Confirm your password" (ngSubmit)="submit()">
          <h3>Confirm your password</h3>
          <p class="hint">{{ p.reason }}. It stays confirmed for 10 minutes in this browser.</p>
          <label class="field"><span>Password</span>
            <input name="pw" type="password" autocomplete="current-password" [(ngModel)]="password" required reaAutofocus aria-label="Password" />
          </label>
          @if (p.error) { <div class="error" role="alert">{{ p.error }}</div> }
          <div class="actions">
            <button type="button" class="btn" (click)="cancel()">Cancel</button>
            <button type="submit" class="btn primary" [disabled]="!password || p.busy">Confirm</button>
          </div>
        </form>
      </div>
    }
  `,
})
export class StepUpDialog {
  protected step = inject(StepUp);
  protected password = '';

  submit() {
    const pw = this.password;
    this.password = '';
    this.step.submit(pw);
  }

  cancel() {
    this.password = '';
    this.step.cancel();
  }
}

/** Short notices (text only), bottom right; above the bottom tabs on phones. */
@Component({
  selector: 'rea-notices',
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [
    `
      :host { position: fixed; right: 16px; bottom: 16px; z-index: 70; display: flex; flex-direction: column; gap: 8px; max-width: min(440px, calc(100vw - 32px)); }
      .n { display: flex; gap: 10px; align-items: flex-start; padding: 10px 12px; border-radius: 10px; border: 1px solid var(--line2); background: var(--card);
        box-shadow: 0 10px 30px rgb(0 0 0 / 45%); font-size: 13px; line-height: 1.45; }
      .n.error { border-color: var(--danger-line); color: var(--danger-text); background: #23171a; }
      .n.warn { border-color: var(--attn-line); color: var(--attn-text); background: var(--attn-bg); }
      .n.ok { border-color: var(--ok-line); color: var(--ok-text); background: var(--ok-bg); }
      .n span { flex: 1; }
      .n button { border: 0; background: none; color: inherit; padding: 0 2px; }
      @media (max-width: 760px) { :host { bottom: calc(88px + var(--safe-bottom)); left: 16px; right: 16px; max-width: none; } }
    `,
  ],
  template: `
    @for (n of notices.list(); track n.id) {
      <div class="n" [class]="'n ' + n.kind" [attr.role]="n.kind === 'error' ? 'alert' : 'status'">
        <span>{{ n.text }}</span><button type="button" aria-label="Dismiss" (click)="notices.dismiss(n.id)">✕</button>
      </div>
    }
  `,
})
export class NoticesView {
  protected notices = inject(Notices);
}

/**
 * Close a pane or tab, or remove a space (contract SpacePage): "Keep terminals running (detach)"
 * or "End terminals"; ending asks once more, explicitly.
 */
@Component({
  selector: 'rea-remove-dialog',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="dialog-backdrop" (click)="cancel.emit()">
      <div class="dialog" role="dialog" [attr.aria-label]="title()" (click)="$event.stopPropagation()">
        <h3>{{ title() }}</h3>
        @if (!confirmEnd()) {
          <p class="hint">{{ count() }} terminal{{ count() === 1 ? '' : 's' }} {{ count() === 1 ? 'is' : 'are' }} in it.
            Detached terminals keep running and stay under Unplaced, on every device.</p>
          <div class="actions">
            <button type="button" class="btn" (click)="cancel.emit()">Cancel</button>
            @if (count() > 0) { <button type="button" class="btn danger" (click)="confirmEnd.set(true)">End terminals</button> }
            <button type="button" class="btn primary" (click)="choose.emit('detach')">{{ count() > 0 ? 'Keep terminals running (detach)' : 'Close' }}</button>
          </div>
        } @else {
          <div class="notice-box bad">End {{ count() }} terminal{{ count() === 1 ? '' : 's' }}? Their programs are stopped on {{ machine() }} and cannot be brought back.</div>
          <div class="actions">
            <button type="button" class="btn" (click)="confirmEnd.set(false)">Back</button>
            <button type="button" class="btn danger-fill" (click)="choose.emit('end')">End {{ count() === 1 ? 'terminal' : 'terminals' }}</button>
          </div>
        }
      </div>
    </div>
  `,
})
export class RemoveDialog {
  readonly title = input.required<string>();
  readonly count = input(0);
  readonly machine = input('the machine');
  readonly choose = output<'detach' | 'end'>();
  readonly cancel = output<void>();
  protected confirmEnd = signal(false);
}

/** A name prompt that keeps what was typed when the Hub refuses it (a conflict). */
@Component({
  selector: 'rea-name-dialog',
  imports: [FormsModule, Autofocus],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="dialog-backdrop" (click)="cancel.emit()">
      <form class="dialog" role="dialog" [attr.aria-label]="title()" (click)="$event.stopPropagation()" (ngSubmit)="save.emit(value)">
        <h3>{{ title() }}</h3>
        <label class="field"><span>{{ label() }}</span>
          <input name="name" [(ngModel)]="value" [attr.maxlength]="label() === 'Name' ? 64 : 1024" reaAutofocus [attr.aria-label]="label()" />
        </label>
        <p class="hint">{{ hint() }}</p>
        @if (error()) { <div class="notice-box attn" role="alert">{{ error() }}</div> }
        <div class="actions">
          <button type="button" class="btn" (click)="cancel.emit()">Cancel</button>
          <button type="submit" class="btn primary" [disabled]="busy()">Save</button>
        </div>
      </form>
    </div>
  `,
})
export class NameDialog {
  readonly title = input.required<string>();
  readonly initial = input('');
  readonly label = input('Name');
  readonly hint = input('Empty uses the folder or a number, as on the desktop.');
  readonly error = input('');
  readonly busy = input(false);
  readonly save = output<string>();
  readonly cancel = output<void>();
  protected value = '';

  ngOnInit() {
    this.value = this.initial();
  }
}
