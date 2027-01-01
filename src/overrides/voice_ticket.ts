import { ApiError, request, serverOrigin } from "@/gateway/api";
import { PostJsonError } from "~/lib/post_json";

const HTTP = /^http/;

/** Replaces the site's `lib/voice_ticket.ts`: the app asks with its token (T308 LVC-03). */
export async function openVoiceTicket(
  conversationId: string
): Promise<{ address: string; ticket: string }> {
  try {
    const { ticket } = await request<{ ticket: string }>(
      "POST",
      `/conversations/${conversationId}/voice`
    );
    const address = `${serverOrigin().replace(HTTP, "ws")}/voice/live`;
    return { address, ticket };
  } catch (error) {
    if (error instanceof ApiError) {
      throw new PostJsonError(error.status, error.errors[0]?.message ?? null);
    }
    throw error;
  }
}
