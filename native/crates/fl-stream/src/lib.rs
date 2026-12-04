//! The streaming parts as plain logic, with no screen: the cleaner every word from chat goes through (`text`), the gate every audience
//! action goes through (`gate`), votes, the guessing game, the prompt jar, dares and pen modifiers, the actions door's rules and the
//! overlay's, the stream board's model, and the Twitch sign-in and events. Each is held to goldens that today's TypeScript writes
//! (`test/native/stream.gen.test.ts` writes `native/goldens/stream/`). The screens that use them are in `fl-app`'s `app/stream/`.

pub mod text;
pub mod hash;
pub mod gate;
pub mod votes;
pub mod guess;
pub mod jar;
pub mod dares;
pub mod twitch;
pub mod eventsub;
pub mod scrub;
pub mod door;
pub mod firebot;
pub mod overlay;
pub mod board;
pub mod quill;
pub mod penmods;
pub mod summary;
pub mod obs;
