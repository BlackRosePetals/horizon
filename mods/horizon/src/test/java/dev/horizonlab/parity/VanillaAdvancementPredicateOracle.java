package dev.horizonlab.parity;

import com.google.gson.*;
import io.netty.buffer.Unpooled;
import java.io.PrintWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.Optional;
import net.minecraft.advancements.predicates.DistancePredicate;
import net.minecraft.advancements.predicates.InputPredicate;
import net.minecraft.advancements.predicates.MinMaxBounds;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.world.entity.player.Input;

/**
 * Original oracle for the two advancement predicates whose semantics changed
 * to match vanilla here: the real {@code DistancePredicate} (built from the
 * case's x/y/z/horizontal/absolute bounds with the vanilla
 * {@code MinMaxBounds.Doubles} factories, then {@code matches(a, b)}) and the
 * real {@code InputPredicate} (one {@code Optional<Boolean>} per field,
 * matched against an {@code Input} built from the case's held booleans, and
 * again against the {@code Input} the vanilla {@code STREAM_CODEC} decodes
 * from the case's flag byte).
 */
public final class VanillaAdvancementPredicateOracle {
    static MinMaxBounds.Doubles bounds(JsonObject all, String key) {
        if (!all.has(key)) return MinMaxBounds.Doubles.ANY;
        var bound = all.getAsJsonObject(key);
        boolean hasMin = bound.has("min"), hasMax = bound.has("max");
        if (hasMin && hasMax) return MinMaxBounds.Doubles.between(bound.get("min").getAsDouble(), bound.get("max").getAsDouble());
        if (hasMin) return MinMaxBounds.Doubles.atLeast(bound.get("min").getAsDouble());
        if (hasMax) return MinMaxBounds.Doubles.atMost(bound.get("max").getAsDouble());
        return MinMaxBounds.Doubles.ANY;
    }

    static Optional<Boolean> asked(JsonObject predicate, String key) {
        return predicate.has(key) ? Optional.of(predicate.get(key).getAsBoolean()) : Optional.empty();
    }

    static double[] point(JsonArray array) {
        return new double[]{array.get(0).getAsDouble(), array.get(1).getAsDouble(), array.get(2).getAsDouble()};
    }

    public static void main(String[] args) throws Exception {
        ParityData.init();
        try (var out = new PrintWriter(Files.newBufferedWriter(Path.of(args[1]), StandardCharsets.UTF_8));
             var lines = Files.lines(Path.of(args[0]))) {
            int n = 0;
            for (var line : (Iterable<String>) lines::iterator) {
                var c = JsonParser.parseString(line).getAsJsonObject();
                out.println("== " + n++);
                var distance = c.getAsJsonObject("distance");
                var bounds = distance.getAsJsonObject("bounds");
                var predicate = new DistancePredicate(bounds(bounds, "x"), bounds(bounds, "y"), bounds(bounds, "z"),
                        bounds(bounds, "horizontal"), bounds(bounds, "absolute"));
                double[] a = point(distance.getAsJsonArray("a")), b = point(distance.getAsJsonArray("b"));
                out.println(predicate.matches(a[0], a[1], a[2], b[0], b[1], b[2]));
                var input = c.getAsJsonObject("input");
                var asked = input.getAsJsonObject("predicate");
                var held = input.getAsJsonObject("held");
                var inputPredicate = new InputPredicate(asked(asked, "forward"), asked(asked, "backward"),
                        asked(asked, "left"), asked(asked, "right"), asked(asked, "jump"), asked(asked, "sneak"),
                        asked(asked, "sprint"));
                var heldInput = new Input(held.get("forward").getAsBoolean(), held.get("backward").getAsBoolean(),
                        held.get("left").getAsBoolean(), held.get("right").getAsBoolean(), held.get("jump").getAsBoolean(),
                        held.get("shift").getAsBoolean(), held.get("sprint").getAsBoolean());
                out.println(inputPredicate.matches(heldInput));
                byte flags = (byte) input.get("flags").getAsInt();
                var decoded = Input.STREAM_CODEC.decode(new FriendlyByteBuf(Unpooled.wrappedBuffer(new byte[]{flags})));
                out.println(inputPredicate.matches(decoded));
            }
        }
        System.exit(0);
    }
}
