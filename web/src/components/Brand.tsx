/** 20c's mark and name: the desktop's top bar, and a phone's chart toolbar in its place. */
export function Brand() {
  return (
    <div class="brand">
      <img src="/mark.svg" width="29" height="23" alt="20c Terminal" />
      <span class="brand-name" aria-hidden="true">
        <b>20C</b>
        <i>
          {[...'TERMINAL'].map((c) => (
            <span>{c}</span>
          ))}
        </i>
      </span>
    </div>
  );
}
