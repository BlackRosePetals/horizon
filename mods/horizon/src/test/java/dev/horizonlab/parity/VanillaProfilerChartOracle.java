package dev.horizonlab.parity;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import it.unimi.dsi.fastutil.objects.Object2LongMap;
import it.unimi.dsi.fastutil.objects.Object2LongMaps;
import java.io.BufferedWriter;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.text.DecimalFormat;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.client.gui.components.debugchart.ProfilerPieChart;
import net.minecraft.util.profiling.FilledProfileResults;
import net.minecraft.util.profiling.ProfilerPathEntry;
import net.minecraft.util.profiling.ResultField;

/**
 * The profiler pie chart's data and keys: a real FilledProfileResults over each case's entries, getTimes on
 * every queried path (ResultField shares, order, colour, ProfilerPieChart.PERCENTAGE_FORMAT), then
 * ProfilerPieChart.profilerPieChartKeyPress for each number key and the path it leaves. No window, font or
 * game: the chart is built with no font, which the key handling never reads.
 */
public final class VanillaProfilerChartOracle {
    private static ProfilerPathEntry entry(long duration) {
        return new ProfilerPathEntry() {
            @Override
            public long getDuration() {
                return duration;
            }

            @Override
            public long getMaxDuration() {
                return duration;
            }

            @Override
            public long getCount() {
                return 1L;
            }

            @Override
            public Object2LongMap<String> getCounters() {
                return Object2LongMaps.emptyMap();
            }
        };
    }

    private static String path(JsonElement segments) {
        StringBuilder path = new StringBuilder("root");
        for (JsonElement segment : segments.getAsJsonArray()) {
            path.append('\u001e').append(segment.getAsString());
        }
        return path.toString();
    }

    public static void main(String[] args) throws Exception {
        Field formatField = ProfilerPieChart.class.getDeclaredField("PERCENTAGE_FORMAT");
        formatField.setAccessible(true);
        DecimalFormat format = (DecimalFormat) formatField.get(null);
        Field treePath = ProfilerPieChart.class.getDeclaredField("profilerTreePath");
        treePath.setAccessible(true);
        try (BufferedWriter out = Files.newBufferedWriter(Path.of(args[1]))) {
            int n = 0;
            for (String line : Files.readAllLines(Path.of(args[0]))) {
                JsonObject c = JsonParser.parseString(line).getAsJsonObject();
                out.write("== " + n++ + "\n");
                Map<String, ProfilerPathEntry> entries = new HashMap<>();
                Map<String, Long> durations = new HashMap<>();
                for (JsonElement e : c.getAsJsonArray("entries")) {
                    JsonArray pair = e.getAsJsonArray();
                    durations.merge(path(pair.get(0)), pair.get(1).getAsLong(), Long::sum);
                }
                durations.forEach((key, value) -> entries.put(key, entry(value)));
                FilledProfileResults results = new FilledProfileResults(entries, 0L, 0, 1_000_000_000L, 20);
                for (JsonElement q : c.getAsJsonArray("queries")) {
                    String queried = path(q);
                    out.write("times " + queried.substring(Math.min(queried.length(), 5)).replace('\u001e', '.') + "\n");
                    for (ResultField f : results.getTimes(queried)) {
                        out.write(f.name.replace('\u001e', '.') + "|"
                            + String.format("%016x", Double.doubleToRawLongBits(f.percentage)) + "|"
                            + String.format("%016x", Double.doubleToRawLongBits(f.globalPercentage)) + "|"
                            + format.format(f.percentage) + "%|" + format.format(f.globalPercentage) + "%|"
                            + f.getColor() + "\n");
                    }
                }
                ProfilerPieChart chart = new ProfilerPieChart(null);
                chart.setPieChartResults(results);
                for (JsonElement k : c.getAsJsonArray("keys")) {
                    int digit = k.getAsInt();
                    chart.profilerPieChartKeyPress(digit);
                    String at = (String) treePath.get(chart);
                    List<ResultField> shown = results.getTimes(at);
                    out.write("key " + digit + " " + at.replace('\u001e', '.') + " " + shown.size() + "\n");
                }
            }
        }
    }
}
