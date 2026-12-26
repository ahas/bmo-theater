import { lenientStreamReading, useRelayStream } from "bmo-ui/app/domain/relay-stream";

import { STREAM_KINDS } from "../../shared/types";

import type { StreamReading } from "bmo-ui/app/domain/relay-stream";
import type { StreamEvent } from "../../shared/types";

// The theater service's event stream as the screens read it (`docs/api.md`, 「Events the theater publishes」),
// through the console's relay. The browser resumes it after the last event it read; where the service no
// longer keeps the events since then it refuses the stream, and the screen opens it afresh and reads what it
// shows again.

/** Calls `onEvent` with each event while the screen holding it stands, and `onReset` each time it is opened afresh. */
export function useTheaterStream(service: string, onEvent: (event: StreamEvent) => void, onReset: () => void): void {
  const read = lenientStreamReading as StreamReading<StreamEvent>;
  // An event that does not read, or that the screen cannot take, is passed over; the next one says where things stand.
  const heard = (event: StreamEvent): void => {
    try {
      onEvent(event);
    } catch {
      // Passed over.
    }
  };

  useRelayStream(service, { path: "/events", kinds: STREAM_KINDS, read, onEvent: heard, onReset });
}
