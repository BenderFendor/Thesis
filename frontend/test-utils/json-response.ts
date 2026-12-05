import type { ApiJsonValue } from "@/lib/api/types";

type ResponseBytes = Uint8Array<ArrayBuffer>;

const EMPTY_BYTE_LENGTH = 0;
const OK_STATUS = 200;
const LAST_OK_STATUS = 299;

/**
 * A fetch response with a JSON body, for tests in jsdom, which has no `Response`.
 */
class JsonResponse implements Response {
  readonly body = null;
  readonly bodyUsed = false;
  readonly headers = new Headers();
  readonly ok: boolean;
  readonly redirected = false;
  readonly status: number;
  readonly statusText = "";
  readonly type: ResponseType = "default";
  readonly url = "";
  readonly #payload: ApiJsonValue;

  constructor(payload: ApiJsonValue, status = OK_STATUS) {
    this.#payload = payload;
    this.status = status;
    this.ok = status >= OK_STATUS && status <= LAST_OK_STATUS;
  }

  arrayBuffer(): Promise<ArrayBuffer> {
    return Promise.resolve(new ArrayBuffer(EMPTY_BYTE_LENGTH));
  }

  blob(): Promise<Blob> {
    return Promise.resolve(new Blob());
  }

  bytes(): Promise<ResponseBytes> {
    return Promise.resolve(new Uint8Array<ArrayBuffer>(new ArrayBuffer(EMPTY_BYTE_LENGTH)));
  }

  clone(): Response {
    return new JsonResponse(this.#payload, this.status);
  }

  formData(): Promise<FormData> {
    return Promise.resolve(new FormData());
  }

  json(): Promise<ApiJsonValue> {
    return Promise.resolve(this.#payload);
  }

  text(): Promise<string> {
    return Promise.resolve(JSON.stringify(this.#payload));
  }
}

export { JsonResponse };
