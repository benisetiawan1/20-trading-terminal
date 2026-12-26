import { createSignal, Show } from 'solid-js';
import { api, errorText, type AccountStatus } from '../lib/api';
import { Icon } from '../lib/icons';
import { startOver } from '../lib/owner';
import { noteAccount, username } from '../lib/username';
import { UsernameClaim } from './Username';
import { deviceZone, formatDateTime, LOCAL_ZONE, offsetMinutes, timeZone } from '../lib/timezone';
import { tl } from '../lib/i18n';

/** The clock the reader reads the page in, which their messages follow. */
export const clock = () => {
  const zone = timeZone() === LOCAL_ZONE ? deviceZone() : timeZone();
  return { zone, offsetMinutes: offsetMinutes(timeZone(), Date.now()) };
};

/** Whether the server is in local mode (bins/server local), once the card has asked. */
const [localServer, setLocalServer] = createSignal(false);
export { localServer };

export function AccountCard(props: { onSignedIn?: () => void }) {
  const [status, setStatus] = createSignal<AccountStatus | null>(null);
  const [error, setError] = createSignal<string | null>(null);
  const [leaving, setLeaving] = createSignal(false);

  const load = async () => {
    try {
      const next = await api.account();
      setStatus(next);
      setLocalServer(!!next.local);
      setError(null);
      noteAccount(next.account);
      if (next.account) props.onSignedIn?.();
    } catch (e) {
      setError(errorText(e));
    }
  };
  void load();

  const signOut = async () => {
    if (!confirm(tl('Sign out of this browser? Everything stays with your account; this browser starts empty until you sign in again.'))) return;
    setLeaving(true);
    // Ended on the server when it can be; dropped here whatever happens.
    await api.signOut().catch(() => undefined);
    startOver();
  };
  const signOutEverywhere = async () => {
    if (!confirm(tl('Sign out of every browser signed in to this account, this one too? Each one has to sign in again.'))) return;
    setLeaving(true);
    try {
      await api.signOutEverywhere();
      startOver();
    } catch (e) {
      setLeaving(false);
      setError(errorText(e));
    }
  };

  return (
    <>
      <Show when={status()} fallback={<div class="dim">{tl(error() ?? 'Reading…')}</div>}>
        {(s) => (
          <Show
            when={s().account}
            fallback={
              <div class="set-card">
                <div class="set-account">
                  <span class="avatar out">
                    <Icon name="user" size={18} />
                  </span>
                  <div class="who">
                    <b>{tl('Not signed in')}</b>
                    <span class="dim">{tl('This browser keeps its things under its own id only.')}</span>
                  </div>
                </div>
              </div>
            }
          >
            {(a) => (
              <div class="set-card">
                <div class="set-account">
                  <span class="avatar">{(a().name ?? '?').replace(/^@/, '').slice(0, 1).toUpperCase()}</span>
                  <div class="who">
                    <b>{a().name ?? tl('Your account')}</b>
                    <span class="dim">
                      {tl('This server’s own account · since')} {formatDateTime(a().since).slice(0, 10)}
                    </span>
                  </div>
                  {/* On the server's own machine a browser signed out is signed straight back in. */}
                  <Show when={!s().local || s().local?.password}>
                    <button class="btn" disabled={leaving()} onClick={() => void signOut()}>
                      {tl('Sign out of this browser')}
                    </button>
                  </Show>
                </div>
                <div class="set-username">
                  <div class="set-username-head">
                    <b>{tl('Username')}</b>
                    <Show when={username()} fallback={<span class="dim">{tl('not chosen yet')}</span>}>
                      {(u) => <span class="uname-kept">@{u()}</span>}
                    </Show>
                  </div>
                  <p class="note">{tl('What you go by in the chat and on the Frost Scripts you share. Change it any time: a name you leave stays yours.')}</p>
                  <UsernameClaim current={username()} />
                </div>
                <Show when={!s().local || s().local?.password}>
                  <div class="set-actions">
                    <span class="dim">
                      {tl('Signed in on')} {a().devices ?? 1} {tl('browser')}{(a().devices ?? 1) === 1 ? '' : 's'}.
                    </span>
                    <button class="btn" disabled={leaving()} onClick={() => void signOutEverywhere()}>
                      {tl('Sign out everywhere')}
                    </button>
                  </div>
                </Show>
                <p class="note">
                  {s().local
                    ? s().local?.password
                      ? tl('Local mode: every browser that enters this server’s password once is signed in to this account. Lost a device? Sign out everywhere here.')
                      : tl('Local mode: every browser on the machine this server runs on signs in to this account by itself. Other devices are refused until CENTRA_LOCAL_PASSWORD is set on the server.')
                    : tl('This server has no sign-in of its own.')}
                </p>
              </div>
            )}
          </Show>
        )}
      </Show>
      <Show when={error()}>{(e) => <div class="warn">▲ {tl(e())}</div>}</Show>
    </>
  );
}
