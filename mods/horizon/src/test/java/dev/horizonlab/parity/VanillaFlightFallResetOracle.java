package dev.horizonlab.parity;

import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.player.Abilities;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.GameType;

/**
 * The shipped Player.aiStep flying reset only: with abilities.flying set and
 * a preset fall distance, aiStep resets it exactly when the player is not a
 * passenger. The reset is recorded (and stops the step there); for a
 * passenger the step is stopped at the first service past the gate, so the
 * printed fall distance is the gate's outcome either way. Services before
 * the gate (regeneration, inventory tick) are controlled no-ops.
 */
public final class VanillaFlightFallResetOracle {
    static Object unsafe;
    static Method allocate;

    static Field field(Class<?> type, String name) throws Exception {
        for (Class<?> c = type; c != null; c = c.getSuperclass()) {
            try {
                var f = c.getDeclaredField(name);
                f.setAccessible(true);
                return f;
            } catch (NoSuchFieldException ignored) {
            }
        }
        throw new NoSuchFieldException(name);
    }

    static final class Stop extends RuntimeException {}

    static final class Level extends ServerLevel {
        Level() { super(null, null, null, null, null, null, List.of(), false); }
        @Override public long getGameTime() { return 0L; }
    }

    static final class EmptyInventory extends Inventory {
        EmptyInventory() { super(null, null); }
        @Override public void tick() {}
    }

    static final class Actor extends Player {
        boolean reset;
        Actor() { super(null, null); }
        void configure(Level level) { setLevel(level); }
        @Override public GameType gameMode() { return GameType.SURVIVAL; }
        @Override public boolean isSpectator() { return false; }
        @Override public boolean isCreative() { return false; }
        @Override public boolean hasInfiniteMaterials() { return false; }
        @Override public void tickRegeneration() {}
        @Override public void resetFallDistance() {
            reset = true;
            fallDistance = 0.0;
            throw new Stop();
        }
    }

    static Actor actor(Level level, boolean passenger) throws Exception {
        var actor = (Actor) allocate.invoke(unsafe, Actor.class);
        actor.configure(level);
        var abilities = new Abilities();
        abilities.flying = true;
        field(Player.class, "abilities").set(actor, abilities);
        field(Player.class, "inventory").set(actor, allocate.invoke(unsafe, EmptyInventory.class));
        actor.fallDistance = 30.0;
        if (passenger) {
            var vehicle = (Actor) allocate.invoke(unsafe, Actor.class);
            field(net.minecraft.world.entity.Entity.class, "vehicle").set(actor, vehicle);
        }
        return actor;
    }

    public static void main(String[] args) throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        var u = Class.forName("sun.misc.Unsafe");
        unsafe = field(u, "theUnsafe").get(null);
        allocate = u.getMethod("allocateInstance", Class.class);
        var level = (Level) allocate.invoke(unsafe, Level.class);
        try (var out = Files.newBufferedWriter(Path.of(args[0]))) {
            for (boolean passenger : new boolean[] {true, false}) {
                var actor = actor(level, passenger);
                String stopped = "completed";
                try {
                    actor.aiStep();
                } catch (Stop stop) {
                    stopped = "reset";
                } catch (Throwable t) {
                    stopped = t.getClass().getSimpleName();
                }
                out.write((passenger ? "flying_passenger" : "flying_nonpassenger")
                        + " " + actor.reset + " " + Long.toHexString(Double.doubleToRawLongBits(actor.fallDistance))
                        + " " + stopped + "\n");
            }
        }
    }
}
