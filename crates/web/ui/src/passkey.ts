import { post } from "./api";

type Json = Record<string, unknown>;
interface Listed {
  id: string;
  [field: string]: unknown;
}
interface Options {
  publicKey: Json & { challenge: string; user?: Json & { id: string }; allowCredentials?: Listed[]; excludeCredentials?: Listed[] };
}

export const bytes = (text: string) =>
  Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));

const text = (buffer: ArrayBuffer) =>
  btoa(String.fromCharCode(...new Uint8Array(buffer)))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");

const listed = (list?: Listed[]) => list?.map((item) => ({ ...item, id: bytes(item.id) }));

async function create({ publicKey: key }: Options) {
  const credential = (await navigator.credentials.create({
    publicKey: {
      ...key,
      challenge: bytes(key.challenge),
      user: { ...key.user!, id: bytes(key.user!.id) },
      excludeCredentials: listed(key.excludeCredentials),
    } as unknown as PublicKeyCredentialCreationOptions,
  })) as PublicKeyCredential;
  const response = credential.response as AuthenticatorAttestationResponse;
  return {
    id: credential.id,
    rawId: text(credential.rawId),
    type: credential.type,
    extensions: credential.getClientExtensionResults(),
    response: {
      clientDataJSON: text(response.clientDataJSON),
      attestationObject: text(response.attestationObject),
      transports: response.getTransports?.() ?? [],
    },
  };
}

async function use({ publicKey: key }: Options) {
  const credential = (await navigator.credentials.get({
    publicKey: {
      ...key,
      challenge: bytes(key.challenge),
      allowCredentials: listed(key.allowCredentials),
    } as unknown as PublicKeyCredentialRequestOptions,
  })) as PublicKeyCredential;
  const response = credential.response as AuthenticatorAssertionResponse;
  return {
    id: credential.id,
    rawId: text(credential.rawId),
    type: credential.type,
    extensions: credential.getClientExtensionResults(),
    response: {
      authenticatorData: text(response.authenticatorData),
      clientDataJSON: text(response.clientDataJSON),
      signature: text(response.signature),
      userHandle: response.userHandle ? text(response.userHandle) : null,
    },
  };
}

export async function register() {
  const credential = await create(await post<Options>("/api/pair/passkey"));
  await post("/api/pair/finish", { credential });
}

export async function pairWithExisting() {
  const credential = await use(await post<Options>("/api/pair/login"));
  await post("/api/pair/login/finish", { credential });
}

export async function logIn() {
  const credential = await use(await post<Options>("/api/login"));
  await post("/api/login/finish", { credential });
}

export async function confirm() {
  return use(await post<Options>("/api/passkey"));
}
