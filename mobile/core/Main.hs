{-# LANGUAGE OverloadedStrings #-}

{- | The module the phone runs.

@read_kel(ptr, len)@ reads a KERI event log and returns a pointer to a 4-byte
little-endian length followed by that many bytes of UTF-8 JSON: @{"events":[…]}@
or @{"error":"…"}@. The caller allocates the input with @malloc@ and frees both
buffers with @free@. As in ckeri's parser, no signature is verified.
-}
module Main (main) where

import Data.Aeson (Value, encode, object, (.=))
import Data.ByteString qualified as BS
import Data.ByteString.Lazy qualified as BL
import Data.ByteString.Unsafe (unsafeUseAsCStringLen)
import Data.Word (Word32, Word8)
import Foreign (Ptr, castPtr, copyBytes, mallocBytes, plusPtr, poke)
import KERI.EventLog.Stream (
    EventHeader (..),
    StreamEvent (..),
    streamEvents,
 )

-- | Never run: a reactor has no entry point, and cabal wants one named.
main :: IO ()
main = pure ()

foreign export ccall "read_kel" readKel :: Ptr Word8 -> Int -> IO (Ptr Word8)

readKel :: Ptr Word8 -> Int -> IO (Ptr Word8)
readKel input size = do
    stream <- BS.packCStringLen (castPtr input, size)
    prefixed (BL.toStrict (encode (report (streamEvents stream))))

report :: Either String [StreamEvent] -> Value
report (Left why) = object ["error" .= why]
report (Right events) = object ["events" .= map event events]

event :: StreamEvent -> Value
event e =
    object
        [ "type" .= headerType header
        , "sequence" .= headerSequence header
        , "aid" .= headerAid header
        , "digest" .= headerDigest header
        , "signatures" .= length (streamControllerSignatures e)
        , "receipts" .= length (streamWitnessSignatures e)
        ]
  where
    header = streamHeader e

prefixed :: BS.ByteString -> IO (Ptr Word8)
prefixed bytes = unsafeUseAsCStringLen bytes $ \(source, size) -> do
    out <- mallocBytes (4 + size)
    poke (castPtr out) (fromIntegral size :: Word32)
    copyBytes (out `plusPtr` 4) source size
    pure out
